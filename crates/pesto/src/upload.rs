//! Full upload pipeline: compress → post → NZB → history → notifications →
//! hooks.
//!
//! [`run_upload`] is the single entry point for embedding callers (upapasta).
//! The `pesto` CLI has its own equivalent in `bin/pesto.rs`; the two will
//! converge over time.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use anyhow::Context;

use crate::compress::ArchiveFormat;
use crate::config::{Config, ObfuscateMode};
use crate::poster::PostedSegment;
use crate::progress::ProgressSender;

/// The result of a completed upload pipeline.
pub struct UploadOutcome {
    pub segments: Vec<PostedSegment>,
    pub groups: Vec<String>,
    pub cancelled: bool,
    pub had_failures: bool,
    /// STAT path failed without a 430. Never unblocked by `allow_incomplete_nzb`.
    pub inconclusive: Vec<String>,
    pub nzb_path: Option<PathBuf>,
    pub total_bytes: u64,
    /// See [`crate::poster::PostOutcome::failure_reason`]: set when
    /// `cancelled` is true because the run failed (not because the user
    /// cancelled it), so callers can tell the two apart instead of showing a
    /// generic "cancelled" state for an actual failure (issue #57).
    pub failure_reason: Option<String>,
}

/// Run the complete upload pipeline.
///
/// `entry_paths` are the original user-specified paths; they are used to derive
/// the NZB output stem and are passed to the hooks as-is.
/// `entry_label` is the display name written to history and passed to hooks.
/// `write_history` controls whether a record is appended to the shared
/// pesto history file after a successful upload.
/// `pause`, when given, suspends the posting phase at the next segment-batch
/// boundary while `true` — see [`crate::poster::post_files_inner`]'s doc for
/// the same scoping `cancel` already has (PAR2/compression/check still run
/// to completion).
#[allow(clippy::too_many_arguments)]
pub async fn run_upload(
    config: &Config,
    entry_paths: &[PathBuf],
    entry_label: &str,
    progress_tx: Option<ProgressSender>,
    cancel: Option<Arc<AtomicBool>>,
    nzb_out_override: Option<PathBuf>,
    write_history: bool,
    pause: Option<Arc<AtomicBool>>,
) -> anyhow::Result<UploadOutcome> {
    let upload_start = std::time::Instant::now();
    let mut inputs =
        crate::walk::expand_inputs_with_options(entry_paths, &config.exclude, config.no_exclude)?;
    crate::walk::apply_ext_filter(&mut inputs, &config.ext, entry_label)?;
    let total_bytes: u64 = inputs
        .iter()
        .filter_map(|f| std::fs::metadata(&f.path).ok())
        .map(|m| m.len())
        .sum();

    // ── Compression ──────────────────────────────────────────────────────────
    let compress_format_str: Option<String> = config.compress_format.clone().or_else(|| {
        if config.compress_password.is_some() {
            Some("7z".to_string())
        } else {
            None
        }
    });
    let effective_password: Option<String> = config.compress_password.clone();
    let compress_temp_dir: Option<PathBuf>;
    // See the CLI pipeline: `light` compression publishes one opaque archive
    // identity consistently in the wire headers, NZB and PAR2 metadata.
    let mut light_compressed_prefix: Option<String> = None;
    let mut created_format: Option<ArchiveFormat> = None;

    if let Some(fmt_str) = &compress_format_str {
        let format = ArchiveFormat::parse(fmt_str).ok_or_else(|| {
            anyhow::anyhow!("unknown compression format `{fmt_str}`; supported: 7z, zip, rar")
        })?;
        created_format = Some(format);

        let client_archive_stem = upload_root(&inputs)
            .or_else(|| {
                inputs.first().map(|f| {
                    PathBuf::from(&f.name)
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()
                })
            })
            .filter(|stem| !stem.is_empty())
            .unwrap_or_else(|| "archive".to_string());

        let archive_stem = if config.obfuscate != ObfuscateMode::None {
            crate::article::obfuscated_name()
        } else {
            client_archive_stem.clone()
        };
        if config.obfuscate == ObfuscateMode::Light {
            light_compressed_prefix = Some(archive_stem.clone());
        }

        let tmp_dir = std::env::temp_dir().join(format!(
            "pesto_compress_{}_{}",
            std::process::id(),
            entry_label
        ));
        compress_temp_dir = Some(tmp_dir.clone());

        let fs_paths: Vec<PathBuf> = collect_compress_roots(&inputs);
        let compress_input_bytes: u64 = fs_paths.iter().map(|p| dir_or_file_size(p)).sum();

        crate::memory::set_phase(crate::memory::Phase::Compress);
        emit(
            &progress_tx,
            crate::progress::ProgressEvent::CompressStarted {
                total_bytes: compress_input_bytes,
            },
        );

        // Poll total bytes written under tmp_dir every 200 ms for a live
        // progress bar. Summing the whole (per-run, exclusive) directory
        // rather than watching one fixed name keeps this correct whether
        // compression produces a single archive or, with
        // `compress_volume_size`, several `stem.partNN.rar` / `stem.7z.NNN`
        // volumes.
        let poll_tx = progress_tx.clone();
        let poll_dir = tmp_dir.clone();
        let poll_handle = tokio::spawn(async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_millis(200));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                interval.tick().await;
                if let Some(ref tx) = poll_tx {
                    let bytes_written = dir_or_file_size(&poll_dir);
                    let _ =
                        tx.send(crate::progress::ProgressEvent::CompressProgress { bytes_written });
                }
            }
        });

        let compress_inputs = fs_paths;
        let compress_stem = archive_stem.clone();
        let compress_dest = tmp_dir;
        let compress_pass = effective_password.clone();
        let compress_volume_size = config.compress_volume_size.clone();
        let compress_level = config.compress_level;
        let result = tokio::task::spawn_blocking(move || {
            crate::compress::compress_at_level(
                &compress_inputs,
                &compress_stem,
                &compress_dest,
                format,
                compress_pass.as_deref(),
                compress_volume_size.as_deref(),
                compress_level,
            )
        })
        .await
        .context("compressor task panicked")??;

        poll_handle.abort();
        emit(&progress_tx, crate::progress::ProgressEvent::CompressDone);

        inputs = std::iter::once(result.path)
            .chain(result.extra_paths)
            .map(|path| {
                let published_stem = if config.obfuscate == ObfuscateMode::Light {
                    &archive_stem
                } else {
                    &client_archive_stem
                };
                let name =
                    crate::compress::client_archive_name(&path, &archive_stem, published_stem);
                crate::walk::InputFile { path, name }
            })
            .collect();
    } else {
        compress_temp_dir = None;
    }
    // ─────────────────────────────────────────────────────────────────────────

    // Derive NZB output path (override > nzb_dir/stem.nzb > ./stem.nzb).
    // Always derive the stem from the original entry_paths so compression or
    // obfuscation does not leak randomised archive names into the filename.
    let nzb_base: Option<PathBuf> = nzb_out_override.or_else(|| {
        let stem = entry_paths
            .first()
            .and_then(|p| {
                p.file_name().map(|s| {
                    // Release directories use the full folder name as the NZB
                    // stem — calling file_stem() would strip codec tags like
                    // "264" from "H.264" or "0" from "AAC2.0".
                    if p.is_dir() {
                        s.to_string_lossy().into_owned()
                    } else {
                        Path::new(s)
                            .file_stem()
                            .unwrap_or(s)
                            .to_string_lossy()
                            .into_owned()
                    }
                })
            })
            .or_else(|| upload_root(&inputs))
            .or_else(|| {
                inputs.first().map(|f| {
                    let top = f.name.split('/').next().unwrap_or(&f.name);
                    // When the name has a slash, top is a directory component —
                    // use it as-is to avoid stripping codec tags.
                    if f.name.contains('/') {
                        top.to_owned()
                    } else {
                        PathBuf::from(top)
                            .file_stem()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned()
                    }
                })
            })?;
        let base = if let Some(dir) = &config.nzb_dir {
            expand_tilde(dir).join(&stem)
        } else {
            PathBuf::from(&stem)
        };
        let mut s = base.into_os_string();
        s.push(".nzb");
        Some(PathBuf::from(s))
    });

    let resume_path = nzb_base.as_ref().map(|p| p.with_extension("pesto-state"));

    // ── Post ─────────────────────────────────────────────────────────────────
    let post_tx = progress_tx.clone();
    let outcome = crate::poster::post_files_inner_with_release_prefix(
        config,
        &inputs,
        post_tx,
        resume_path.as_deref(),
        cancel.clone(),
        Some(entry_label),
        None,
        pause,
        light_compressed_prefix.as_deref(),
    )
    .await?;
    // ─────────────────────────────────────────────────────────────────────────

    let has_post_failures = !outcome.failures.is_empty();
    // Set when the streaming check still can't confirm some articles after
    // every repost attempt. Kept separate from `has_post_failures` because
    // `--allow-incomplete-nzb` only opts back into publishing past *this*
    // kind of gap, not a genuine POST failure, and never past Inconclusive.
    let has_confirmed_missing = !outcome.still_missing.is_empty();
    let has_inconclusive = !outcome.inconclusive.is_empty();
    let cancelled = outcome.cancelled || cancel.as_ref().is_some_and(|f| f.load(Ordering::Relaxed));

    if has_confirmed_missing {
        for id in &outcome.still_missing {
            emit_status(&progress_tx, format!("  missing: {id}"));
        }
        tracing::error!(
            count = outcome.still_missing.len(),
            ids = ?outcome.still_missing,
            "check: articles still missing after every repost attempt"
        );
    }
    if has_inconclusive {
        for id in &outcome.inconclusive {
            emit_status(&progress_tx, format!("  inconclusive: {id}"));
        }
        tracing::error!(
            count = outcome.inconclusive.len(),
            ids = ?outcome.inconclusive,
            "check: articles inconclusive (check path failed — not a confirmed gap)"
        );
    }

    // POST failures and Inconclusive always refuse the NZB.
    // `--allow-incomplete-nzb` unblocks only MissingConfirmed.
    let write_blocked = crate::poster::nzb_write_decision(
        has_post_failures,
        has_confirmed_missing,
        has_inconclusive,
        config.allow_incomplete_nzb,
    ) == crate::poster::NzbWriteDecision::Refuse;

    // ── Write NZB ────────────────────────────────────────────────────────────
    let nzb_path: Option<PathBuf> =
        if outcome.segments.is_empty() || config.dry_run || config.par2_only || write_blocked {
            None
        } else if let Some(base) = nzb_base {
            let out = versioned_nzb_path(&base).await;
            let nzb_meta = crate::nzb::NzbMeta {
                name: config.nzb_title.clone().or_else(|| {
                    entry_paths
                        .first()
                        .and_then(|p| p.file_name())
                        .map(|n| n.to_string_lossy().into_owned())
                }),
                password: config
                    .nzb_password
                    .clone()
                    .or_else(|| effective_password.clone()),
                category: config.nzb_category.clone(),
                tmdb_id: config.tmdb_id.clone(),
                imdb_id: config.imdb_id.clone(),
                tvdb_id: config.tvdb_id.clone(),
                mal_id: config.mal_id.clone(),
                tags: config
                    .nzb_tags
                    .iter()
                    .cloned()
                    .chain(crate::compress::archive_tag(
                        created_format.map(|f| (f, config.compress_level)),
                        inputs.iter().map(|f| (f.name.as_str(), f.path.as_path())),
                        effective_password.as_deref(),
                    ))
                    .collect(),
            };
            crate::memory::set_phase(crate::memory::Phase::Nzb);
            let xml = crate::nzb::generate(
                &outcome.groups,
                &outcome.segments,
                &nzb_meta,
                config.obfuscate,
            );
            match crate::nzb::write_file(&out, xml.as_bytes()) {
                Ok(()) => {
                    emit_status(&progress_tx, format!("wrote nzb: {}", out.display()));

                    if write_history && !config.dry_run {
                        let par2_str;
                        let par2_pct = if config.par2 > 0 {
                            par2_str = format!("{}%", config.par2);
                            Some(par2_str.as_str())
                        } else {
                            None
                        };
                        // The server(s) that actually accepted an article
                        // (`outcome.servers`), not just the statically
                        // configured primary — see the analogous comment on
                        // `group` below.
                        let history_servers_str = outcome.servers.join(", ");
                        let wire_subjects_vec = crate::nzb::wire_subjects(&outcome.segments);
                        crate::history::record_upload(
                            &crate::history::UploadRecord {
                                name: entry_label,
                                obfuscated_name: if config.obfuscate != ObfuscateMode::None {
                                    Some(entry_label)
                                } else {
                                    None
                                },
                                password: effective_password.as_deref(),
                                total_bytes,
                                // The group actually posted to (`pick_post_group`
                                // chose one at random from `config.groups`), not
                                // the configured list's static first entry.
                                group: outcome.groups.first().map(String::as_str),
                                server: (!history_servers_str.is_empty())
                                    .then_some(history_servers_str.as_str()),
                                par2_redundancy: par2_pct,
                                duration_secs: upload_start.elapsed().as_secs_f64(),
                                nzb_path: Some(&out.display().to_string()),
                                subject: config.nzb_title.as_deref().or(Some(entry_label)),
                                wire_subjects: &wire_subjects_vec,
                            },
                            config.history_dir.as_deref(),
                        );
                    }

                    Some(out)
                }
                Err(e) => {
                    emit_status(&progress_tx, format!("failed to write nzb: {e}"));
                    None
                }
            }
        } else {
            None
        };
    // ─────────────────────────────────────────────────────────────────────────

    // ── Notifications ────────────────────────────────────────────────────────
    let notify_enabled = config.notify.unwrap_or(true)
        && (config.notify_webhook.is_some() || config.notify_ntfy.is_some());
    if notify_enabled && !config.par2_only && !config.dry_run && !cancelled {
        crate::notify::send_all(&crate::notify::NotifyConfig {
            webhook_url: config.notify_webhook.as_deref(),
            ntfy_topic: config.notify_ntfy.as_deref(),
            name: entry_label,
            total_bytes,
            group: outcome.groups.first().map(String::as_str),
            category: config.nzb_category.as_deref(),
            // Reflects true completeness, independent of `allow_incomplete_nzb`
            // — the notification should say "not fully ok" even when the
            // caller chose to publish anyway.
            ok: !(has_post_failures || has_confirmed_missing || has_inconclusive),
        })
        .await;
    }
    // ─────────────────────────────────────────────────────────────────────────

    // ── NFO + post-upload hooks ──────────────────────────────────────────────
    if !cancelled && !write_blocked && !config.par2_only && !config.dry_run {
        // Generate .nfo next to the .nzb (or next to the source files).
        let nfo_path: Option<PathBuf> = if config.nfo {
            let base = nzb_path
                .as_ref()
                .map(|p| p.with_extension("nfo"))
                .or_else(|| {
                    entry_paths
                        .first()
                        .and_then(|p| p.parent())
                        .map(|d| d.join(format!("{entry_label}.nfo")))
                });
            if let Some(ref nfo_out) = base {
                match crate::nfo::generate(entry_paths) {
                    Some(content) => match crate::nfo::write(nfo_out, &content) {
                        Ok(()) => {
                            emit_status(&progress_tx, format!("wrote nfo:  {}", nfo_out.display()));
                            Some(nfo_out.clone())
                        }
                        Err(e) => {
                            emit_status(&progress_tx, format!("nfo write failed: {e}"));
                            None
                        }
                    },
                    None => None,
                }
            } else {
                None
            }
        } else {
            None
        };

        let hook_ctx = crate::hooks::HookContext {
            name: entry_label.to_string(),
            total_bytes,
            input_paths: entry_paths
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join(":"),
            // The server(s) that actually accepted an article, not the
            // static configured primary — same reasoning as `group` below.
            server: outcome
                .servers
                .first()
                .cloned()
                .unwrap_or_else(|| config.host.clone()),
            servers: outcome.servers.join(":"),
            // The group(s) actually posted to, not the static configured
            // list — see the analogous comment on the history record above.
            group: outcome.groups.first().cloned().unwrap_or_default(),
            groups: outcome.groups.join(":"),
            password: config
                .nzb_password
                .as_deref()
                .or(config.compress_password.as_deref())
                .unwrap_or("")
                .to_string(),
            category: config.nzb_category.clone().unwrap_or_default(),
            nzb_title: config.nzb_title.clone().unwrap_or_default(),
            obfuscate: match config.obfuscate {
                ObfuscateMode::None => "none",
                ObfuscateMode::Full => "full",
                ObfuscateMode::Light => "light",
                ObfuscateMode::FullShared => "full-shared",
                ObfuscateMode::Article => "article",
            }
            .to_string(),
            par2: config.par2,
            tags: config.nzb_tags.join(" "),
            nzb_path: nzb_path
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default(),
            nfo_path: nfo_path
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default(),
            wire_subject: crate::nzb::wire_subject(&outcome.segments).unwrap_or_default(),
            incomplete: has_confirmed_missing,
        };
        let hook_cfg = config.clone();
        let log_lines =
            tokio::task::spawn_blocking(move || crate::hooks::run_hooks(&hook_cfg, &hook_ctx))
                .await
                .unwrap_or_else(|e| vec![format!("hook task panicked: {e}")]);
        for line in log_lines {
            emit_status(&progress_tx, format!("[hook] {}", line));
        }
    }
    // ─────────────────────────────────────────────────────────────────────────

    if let Some(dir) = compress_temp_dir {
        let _ = tokio::fs::remove_dir_all(dir).await;
    }
    // Only now — after `post_files_with_progress_and_cancel` has fully
    // drained its internal streaming check/repost queue, which may need to
    // re-read a PAR2 file's bytes — is it safe to remove the PAR2 temp dir.
    // See `poster::par2_temp_dir`'s doc comment for why this used to happen
    // too early.
    if !config.par2_only {
        outcome.cleanup_par2_temp_dir().await;
    }

    Ok(UploadOutcome {
        segments: outcome.segments,
        groups: outcome.groups,
        cancelled,
        // True completeness, independent of `allow_incomplete_nzb` — the
        // caller (e.g. upapasta's catalog) should still be able to tell an
        // upload with confirmed-missing articles apart from a clean one.
        had_failures: has_post_failures || has_confirmed_missing || has_inconclusive,
        inconclusive: outcome.inconclusive,
        nzb_path,
        total_bytes,
        failure_reason: outcome.failure_reason,
    })
}

fn emit(tx: &Option<ProgressSender>, event: crate::progress::ProgressEvent) {
    if let Some(ref tx) = tx {
        let _ = tx.send(event);
    }
}

fn emit_status(tx: &Option<ProgressSender>, text: impl Into<String>) {
    emit(
        tx,
        crate::progress::ProgressEvent::Status { text: text.into() },
    );
}

fn collect_compress_roots(inputs: &[crate::walk::InputFile]) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    for input in inputs {
        let depth = input.name.split('/').count();
        let root = if depth <= 1 {
            input.path.clone()
        } else {
            // Strip `depth - 1` trailing components (everything in `name`
            // after the top-level folder) to land on the top-level folder
            // itself, not its parent. `ancestors().nth(k)` strips `k`
            // trailing components, so `nth(depth)` was one level too high —
            // it landed on the folder's *parent*, which under `--watch`
            // silently pulled in sibling top-level entries (issue #67).
            input
                .path
                .ancestors()
                .nth(depth - 1)
                .filter(|p| !p.as_os_str().is_empty())
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| input.path.clone())
        };
        if !roots.contains(&root) {
            roots.push(root);
        }
    }
    if roots.is_empty() {
        inputs.iter().map(|f| f.path.clone()).collect()
    } else {
        roots
    }
}

fn upload_root(inputs: &[crate::walk::InputFile]) -> Option<String> {
    let mut root: Option<&str> = None;
    for input in inputs {
        let (candidate, _) = input.name.split_once('/')?;
        match root {
            Some(existing) if existing != candidate => return None,
            _ => root = Some(candidate),
        }
    }
    root.map(str::to_string)
}

fn dir_or_file_size(path: &Path) -> u64 {
    match std::fs::metadata(path) {
        Err(_) => 0,
        Ok(m) if m.is_file() => m.len(),
        Ok(_) => {
            let mut total = 0u64;
            if let Ok(rd) = std::fs::read_dir(path) {
                for entry in rd.flatten() {
                    total += dir_or_file_size(&entry.path());
                }
            }
            total
        }
    }
}

fn expand_tilde(path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/") {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(rest);
        }
    } else if path == "~" {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home);
        }
    }
    PathBuf::from(path)
}

/// Return a unique path for the NZB using `O_CREAT|O_EXCL` (atomic create).
///
/// Tries `base.nzb`, then `base.v2.nzb`, `base.v3.nzb`, … until it can
/// exclusively create the file. No stat/exists calls.
async fn versioned_nzb_path(base: &Path) -> PathBuf {
    let bare = base.with_extension("");
    let dir = bare.parent().unwrap_or(Path::new("."));
    let stem = bare.file_name().unwrap_or_default().to_string_lossy();

    let try_create = |path: PathBuf| async move {
        tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .await
            .map(|_| path)
    };

    if let Ok(p) = try_create(dir.join(format!("{stem}.nzb"))).await {
        return p;
    }
    let mut n = 2u32;
    loop {
        let candidate = dir.join(format!("{stem}.v{n}.nzb"));
        if let Ok(p) = try_create(candidate).await {
            return p;
        }
        n += 1;
        if n > 999 {
            return dir.join(format!("{stem}.nzb"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::walk::InputFile;

    #[test]
    fn collect_compress_roots_loose_file_is_the_file_itself() {
        let files = vec![InputFile {
            path: PathBuf::from("/media/downloads/movie.mkv"),
            name: "movie.mkv".to_string(),
        }];
        assert_eq!(
            collect_compress_roots(&files),
            vec![PathBuf::from("/media/downloads/movie.mkv")]
        );
    }

    #[test]
    fn collect_compress_roots_directory_input_strips_correctly() {
        let files = vec![
            InputFile {
                path: PathBuf::from("/media/Show/ep01.mkv"),
                name: "Show/ep01.mkv".to_string(),
            },
            InputFile {
                path: PathBuf::from("/media/Show/ep02.mkv"),
                name: "Show/ep02.mkv".to_string(),
            },
        ];
        assert_eq!(
            collect_compress_roots(&files),
            vec![PathBuf::from("/media/Show")]
        );
    }

    #[test]
    fn collect_compress_roots_nested_subfolder_strips_to_top_level() {
        // Regression test for issue #67: a file nested two levels deep
        // inside the top-level folder (e.g. `Test1/Subs/en.srt`) must still
        // resolve to `Test1`, not to `Test1`'s parent.
        let files = vec![InputFile {
            path: PathBuf::from("/home/user/upload/Test1/Subs/en.srt"),
            name: "Test1/Subs/en.srt".to_string(),
        }];
        assert_eq!(
            collect_compress_roots(&files),
            vec![PathBuf::from("/home/user/upload/Test1")]
        );
    }

    #[test]
    fn collect_compress_roots_relative_folder_resolves_to_folder_itself() {
        // A directory passed with a bare relative path (e.g. `pesto Test1
        // --compress` run from Test1's parent) must still resolve to
        // `Test1`, not fall back to per-file roots or an empty path.
        let files = vec![
            InputFile {
                path: PathBuf::from("Test1/movie.mkv"),
                name: "Test1/movie.mkv".to_string(),
            },
            InputFile {
                path: PathBuf::from("Test1/movie.nfo"),
                name: "Test1/movie.nfo".to_string(),
            },
        ];
        assert_eq!(collect_compress_roots(&files), vec![PathBuf::from("Test1")]);
    }

    #[test]
    fn collect_compress_roots_does_not_leak_sibling_top_level_folders() {
        // Regression test for issue #67: compressing `Test1` under
        // `--watch` must never resolve to the watch directory itself, or
        // sibling entries like `Test2` end up bundled into the same
        // archive.
        let files = vec![
            InputFile {
                path: PathBuf::from("/home/user/upload/Test1/movie.mkv"),
                name: "Test1/movie.mkv".to_string(),
            },
            InputFile {
                path: PathBuf::from("/home/user/upload/Test1/movie.nfo"),
                name: "Test1/movie.nfo".to_string(),
            },
        ];
        let roots = collect_compress_roots(&files);
        assert_eq!(roots, vec![PathBuf::from("/home/user/upload/Test1")]);
        assert!(!roots.contains(&PathBuf::from("/home/user/upload")));
    }
}
