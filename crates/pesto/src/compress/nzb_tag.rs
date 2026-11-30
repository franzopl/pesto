//! `archive:` NZB tag (issue #229).
//!
//! Declares in the `.nzb` how the posted payload is packaged, so an indexer
//! can tell a release that streams without extraction (loose files or a
//! store-mode archive) from one that must be downloaded and extracted first,
//! without fetching any article.
//!
//! The tag only states what pesto **knows**:
//! - pesto created the archive → `archive:<fmt>-store` at the default level 0
//!   (`-mx=0` for 7z/zip, `-m0` for RAR, see `backend.rs`), or
//!   `archive:<fmt>-compressed` with `--compress-level` above 0;
//! - nothing was archived and no input is an archive → `archive:none`;
//! - an input is an archive pesto did not create → pesto reads its headers
//!   from disk (part A of #229): `archive:<fmt>-store`, `archive:<fmt>-compressed`,
//!   or `archive:<fmt>` when encrypted headers hide the mode. An archive it
//!   cannot read leaves the upload without a tag: the tag never guesses.
//!
//! Why this is not redundant with "pesto uses store mode by default": the `.nzb`
//! does not identify its generator, and pesto also posts archives it did not
//! create, so an indexer cannot infer the mode from "this looks like pesto".

use std::path::Path;

use super::ArchiveFormat;

/// Prefix shared by every value, as written in `<meta type="tag">`.
pub const ARCHIVE_TAG_PREFIX: &str = "archive:";

/// Tag for one upload, or `None` when pesto cannot know the packaging.
///
/// `created` is the format and `--compress-level` pesto archived the inputs
/// with (`None` when it posted them as given): level 0 is store mode,
/// anything else `-compressed`; `posted` pairs each published name with the file
/// that goes on the wire. Archives pesto did not create are inspected from
/// disk ([`crate::archive::probe_volumes`]): store, compressed, or format
/// only when their headers are encrypted and `password` does not open them.
/// An archive that cannot be read leaves the whole upload without a tag.
pub fn archive_tag<'a>(
    created: Option<(ArchiveFormat, u8)>,
    posted: impl IntoIterator<Item = (&'a str, &'a Path)>,
    password: Option<&str>,
) -> Option<String> {
    if let Some((format, level)) = created {
        let mode = if level == 0 { "store" } else { "compressed" };
        return Some(format!("{ARCHIVE_TAG_PREFIX}{}-{mode}", format.extension()));
    }
    let posted: Vec<(&str, &Path)> = posted.into_iter().collect();
    if posted.is_empty() {
        return None;
    }
    let sets = crate::archive::archive_sets(posted.iter().copied());
    if sets.is_empty() {
        return Some(format!("{ARCHIVE_TAG_PREFIX}none"));
    }
    let tags: Vec<Option<String>> = sets
        .iter()
        .map(|volumes| match crate::archive::probe_volumes(volumes, password) {
            Ok(info) => Some(info.nzb_tag()),
            Err(error) => {
                tracing::warn!(
                    archive = %volumes[0].display(),
                    error = %format!("{error:#}"),
                    "archive tag: cannot inspect archive; leaving the .nzb without an archive tag"
                );
                None
            }
        })
        .collect();
    combine_archive_tags(tags.iter().map(Option::as_deref))
}

/// One tag for a combined NZB (a `--season` pack) from its entries' tags.
///
/// Any entry without a tag makes the whole pack unknown. Entries that agree
/// keep their tag; entries that disagree become `archive:mixed`.
pub fn combine_archive_tags<'a>(tags: impl IntoIterator<Item = Option<&'a str>>) -> Option<String> {
    let mut combined: Option<&str> = None;
    let mut mixed = false;
    for tag in tags {
        let tag = tag?;
        match combined {
            None => combined = Some(tag),
            Some(previous) if previous != tag => mixed = true,
            Some(_) => {}
        }
    }
    let tag = combined?;
    Some(if mixed {
        format!("{ARCHIVE_TAG_PREFIX}mixed")
    } else {
        tag.to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag(created: Option<(ArchiveFormat, u8)>, names: &[&str], dir: &Path) -> Option<String> {
        let paths: Vec<std::path::PathBuf> = names.iter().map(|n| dir.join(n)).collect();
        let posted = names.iter().copied().zip(paths.iter().map(|p| p.as_path()));
        archive_tag(created, posted, None)
    }

    #[test]
    fn created_archives_are_store_mode() {
        let dir = tempfile::tempdir().unwrap();
        let names = ["x.7z.001"];
        for (format, expected) in [
            (ArchiveFormat::SevenZip, "archive:7z-store"),
            (ArchiveFormat::Zip, "archive:zip-store"),
            (ArchiveFormat::Rar, "archive:rar-store"),
        ] {
            assert_eq!(
                tag(Some((format, 0)), &names, dir.path()).as_deref(),
                Some(expected)
            );
        }
        assert_eq!(
            tag(Some((ArchiveFormat::SevenZip, 5)), &names, dir.path()).as_deref(),
            Some("archive:7z-compressed")
        );
    }

    #[test]
    fn loose_files_are_none() {
        let dir = tempfile::tempdir().unwrap();
        let names = [
            "Movie.2026.1080p.mkv",
            "Movie.2026.1080p.nfo",
            "Sample/sample.mkv",
        ];
        assert_eq!(
            tag(None, &names, dir.path()).as_deref(),
            Some("archive:none")
        );
    }

    #[test]
    fn look_alikes_are_not_archives() {
        let dir = tempfile::tempdir().unwrap();
        for name in [
            "Movie.mp4",
            "Movie.r",
            "Movie.rare",
            "Movie.001",
            "Movie.mkv.001",
            "Movie.z1",
        ] {
            assert_eq!(
                tag(None, &[name], dir.path()).as_deref(),
                Some("archive:none"),
                "{name} is not an archive"
            );
        }
    }

    #[test]
    fn unreadable_archive_leaves_no_tag() {
        // Named like an archive, but garbage (or missing): never guess.
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("Movie.part1.rar"), b"not a rar").unwrap();
        assert_eq!(
            tag(None, &["Movie.nfo", "Movie.part1.rar"], dir.path()),
            None
        );
        assert_eq!(tag(None, &["Missing.7z"], dir.path()), None);
    }

    #[test]
    fn nothing_posted_gets_no_tag() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(tag(None, &[], dir.path()), None);
    }

    #[test]
    fn season_tags_combine() {
        assert_eq!(
            combine_archive_tags([Some("archive:7z-store"), Some("archive:7z-store")]).as_deref(),
            Some("archive:7z-store")
        );
        assert_eq!(
            combine_archive_tags([Some("archive:7z-store"), Some("archive:none")]).as_deref(),
            Some("archive:mixed")
        );
        assert_eq!(
            combine_archive_tags([Some("archive:none"), None, Some("archive:none")]),
            None
        );
        assert_eq!(combine_archive_tags([]), None);
    }
}
