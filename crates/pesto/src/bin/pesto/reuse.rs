//! `--season --reuse-nzb`: adopt episodes that an earlier run already posted.
//!
//! A season pack needs each episode's data segments plus one global PAR2 set
//! computed from the files on disk. When a previous run posted an episode,
//! its `.nzb` already lists those segments, so the episode can join the pack
//! without being posted again (issue #238).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{bail, ensure, Context, Result};
use pesto::compress::ARCHIVE_TAG_PREFIX;
use pesto::config::ObfuscateMode;
use pesto::poster::PostedSegment;
use pesto::walk::{apply_ext_filter, InputFile};

use super::batch::release_label;
use super::upload::{plan_upload_paths, upload_root, UploadParams, UploadResult};

/// Reject settings under which an existing `.nzb` can never be matched to the
/// local files, before anything is posted.
pub(super) fn ensure_supported(params: &UploadParams) -> Result<()> {
    let config = &params.config;
    ensure!(
        config.compress_format.is_none()
            && config.compress_password.is_none()
            && params.archive_password_raw.is_none(),
        "--reuse-nzb cannot be combined with --compress/--password: the season PAR2 must be \
         computed from the archives that were posted, and those are no longer on disk"
    );
    ensure!(
        config.obfuscate != ObfuscateMode::Light,
        "--reuse-nzb cannot be combined with --obfuscate=light: the .nzb holds opaque names \
         that cannot be matched to the local files"
    );
    Ok(())
}

/// Build the result of an already-posted `entry` from its `.nzb`.
///
/// `Ok(None)` means there is nothing to reuse (no `.nzb`, or a `.pesto-state`
/// saying the last run was incomplete) and the entry must be posted. An
/// `.nzb` that exists but does not describe the local files is an error:
/// silently posting the episode again is what the flag is meant to avoid.
pub(super) fn adopt_entry(params: &UploadParams, entry: &Path) -> Result<Option<UploadResult>> {
    let entry_paths = [entry.to_path_buf()];
    let config = &params.config;
    let mut inputs = match params.exclusion_root.as_deref() {
        Some(root) => pesto::walk::expand_inputs_from_root(
            &entry_paths,
            root,
            &config.exclude,
            config.no_exclude,
        )?,
        None => pesto::walk::expand_inputs_with_options(
            &entry_paths,
            &config.exclude,
            config.no_exclude,
        )?,
    };
    apply_ext_filter(&mut inputs, &params.ext_filter, &release_label(entry))?;

    let paths = plan_upload_paths(params, &entry_paths, &inputs);
    if paths.resume_path.as_deref().is_some_and(Path::exists) {
        return Ok(None);
    }
    let Some(base) = paths.nzb_user_dest.filter(|path| path.exists()) else {
        return Ok(None);
    };

    // `nzb_conflict = "rename"` writes later uploads as `<stem>-1.nzb`, …, so
    // the newest usable file wins.
    let mut candidates = vec![base.clone()];
    let stem = base.with_extension("").to_string_lossy().into_owned();
    candidates.extend(
        (1u32..)
            .map(|n| PathBuf::from(format!("{stem}-{n}.nzb")))
            .take_while(|path| path.exists()),
    );
    let mut last_error = None;
    for candidate in candidates.iter().rev() {
        match adopt_nzb(params, &inputs, candidate) {
            Ok(result) => return Ok(Some(result)),
            Err(error) => last_error = Some(error),
        }
    }
    let error = last_error.expect("at least one candidate was tried");
    Err(error).with_context(|| {
        format!(
            "cannot reuse the .nzb of `{}`; remove or rename it to post this episode again",
            entry.display()
        )
    })
}

fn adopt_nzb(params: &UploadParams, inputs: &[InputFile], nzb: &Path) -> Result<UploadResult> {
    let content =
        std::fs::read_to_string(nzb).with_context(|| format!("reading `{}`", nzb.display()))?;
    let parsed =
        pesto::nzb::parse(&content).with_context(|| format!("parsing `{}`", nzb.display()))?;
    ensure!(
        parsed.meta.password == params.config.nzb_password,
        "`{}` was posted with a different archive password",
        nzb.display()
    );
    let nzb_mtime = std::fs::metadata(nzb).and_then(|m| m.modified()).ok();

    let mut files: BTreeMap<String, Vec<PostedSegment>> = BTreeMap::new();
    for segment in parsed.segments {
        files
            .entry(segment.file_name.clone())
            .or_default()
            .push(segment);
    }

    let root = upload_root(inputs).map(|root| format!("{root}/"));
    let mut segments = Vec::new();
    let mut total_bytes = 0u64;
    for input in inputs {
        // The `.nzb` names files relative to a directory entry's own root.
        let published = root
            .as_deref()
            .and_then(|root| input.name.strip_prefix(root))
            .unwrap_or(&input.name);
        let Some(mut found) = files.remove(published) else {
            bail!("`{}` does not contain `{published}`", nzb.display());
        };
        let metadata = std::fs::metadata(&input.path)
            .with_context(|| format!("reading metadata of `{}`", input.path.display()))?;
        if let (Some(posted), Ok(modified)) = (nzb_mtime, metadata.modified()) {
            ensure!(
                modified <= posted,
                "`{}` was modified after `{}` was written",
                input.path.display(),
                nzb.display()
            );
        }
        check_segments(published, &found, metadata.len())
            .with_context(|| format!("checking `{}`", nzb.display()))?;
        // Live uploads key segments by the full relative name. Restoring it
        // keeps same-named files of two episode folders apart in the pack.
        for segment in &mut found {
            segment.file_name = input.name.clone();
        }
        total_bytes += metadata.len();
        segments.extend(found);
    }
    for (name, recovery) in files {
        ensure!(
            name.ends_with(".par2"),
            "`{}` lists `{name}`, which is not among the local files",
            nzb.display()
        );
        segments.extend(recovery);
    }

    Ok(UploadResult {
        segments,
        groups: parsed.groups,
        cancelled: false,
        had_failures: false,
        inconclusive: Vec::new(),
        total_bytes,
        nzb_path: Some(nzb.to_path_buf()),
        posted_paths: inputs.iter().map(|input| input.path.clone()).collect(),
        compress_temp_dir: None,
        archive_tag: parsed
            .meta
            .tags
            .into_iter()
            .find(|tag| tag.starts_with(ARCHIVE_TAG_PREFIX)),
    })
}

/// Check that `segments` (sorted by part) can hold a file of `size` bytes.
///
/// An `.nzb` records encoded article sizes, not the file size. yEnc never
/// shrinks data and at most doubles it, plus line breaks and headers.
fn check_segments(name: &str, segments: &[PostedSegment], size: u64) -> Result<()> {
    ensure!(
        segments
            .iter()
            .zip(1u32..)
            .all(|(segment, part)| segment.part == part),
        "`{name}` has missing or duplicate segments"
    );
    let posted: u64 = segments.iter().map(|segment| segment.bytes).sum();
    let ceiling = size * 5 / 2 + segments.len() as u64 * 4096;
    ensure!(
        (size..=ceiling).contains(&posted),
        "`{name}` is {size} bytes on disk, which does not match the {posted} bytes posted"
    );
    Ok(())
}
