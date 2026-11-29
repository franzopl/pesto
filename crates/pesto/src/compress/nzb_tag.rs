//! `archive:` NZB tag (issue #229).
//!
//! Declares in the `.nzb` how the posted payload is packaged, so an indexer
//! can tell a release that streams without extraction (loose files or a
//! store-mode archive) from one that must be downloaded and extracted first,
//! without fetching any article.
//!
//! The tag only states what pesto **knows**:
//! - pesto created the archive → `archive:<fmt>-store` (every backend runs in
//!   store mode: `-mx=0` for 7z/zip, `-m0` for RAR, see `backend.rs`);
//! - nothing was archived and no input looks like an archive → `archive:none`;
//! - an input is an archive pesto did not create → **no tag**: how it was made
//!   is unknown, and the tag never guesses.
//!
//! Why this is not redundant with "pesto always uses store mode": the `.nzb`
//! does not identify its generator, and pesto also posts archives it did not
//! create, so an indexer cannot infer the mode from "this looks like pesto".

use std::path::Path;

use super::ArchiveFormat;

/// Prefix shared by every value, as written in `<meta type="tag">`.
pub const ARCHIVE_TAG_PREFIX: &str = "archive:";

/// Tag for one upload, or `None` when pesto cannot know the packaging.
///
/// `created` is the format pesto archived the inputs with (`None` when it
/// posted them as given); `posted_names` are the names that go on the wire.
pub fn archive_tag<'a>(
    created: Option<ArchiveFormat>,
    posted_names: impl IntoIterator<Item = &'a str>,
) -> Option<String> {
    if let Some(format) = created {
        return Some(format!("{ARCHIVE_TAG_PREFIX}{}-store", format.extension()));
    }
    let mut any = false;
    for name in posted_names {
        any = true;
        if looks_like_archive(name) {
            return None;
        }
    }
    any.then(|| format!("{ARCHIVE_TAG_PREFIX}none"))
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

/// RAR (`.rar`, `.partNN.rar`, `.rNN`), 7z (`.7z`, `.7z.NNN`) or ZIP
/// (`.zip`, `.zip.NNN`, `.zNN`) by file name, case-insensitively.
fn looks_like_archive(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let file = Path::new(&lower);
    let Some(ext) = file.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    if matches!(ext, "rar" | "7z" | "zip")
        || is_numbered(ext, 'r', 2..=3)
        || is_numbered(ext, 'z', 2..=2)
    {
        return true;
    }
    // Split volumes: `name.7z.001`, `name.zip.001`.
    ext.len() == 3
        && ext.bytes().all(|b| b.is_ascii_digit())
        && file
            .file_stem()
            .and_then(|stem| Path::new(stem).extension())
            .and_then(|e| e.to_str())
            .is_some_and(|inner| matches!(inner, "7z" | "zip"))
}

fn is_numbered(ext: &str, letter: char, digits: std::ops::RangeInclusive<usize>) -> bool {
    ext.strip_prefix(letter).is_some_and(|rest| {
        digits.contains(&rest.len()) && rest.bytes().all(|b| b.is_ascii_digit())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn created_archives_are_store_mode() {
        let names = ["x.7z.001"];
        assert_eq!(
            archive_tag(Some(ArchiveFormat::SevenZip), names).as_deref(),
            Some("archive:7z-store")
        );
        assert_eq!(
            archive_tag(Some(ArchiveFormat::Zip), names).as_deref(),
            Some("archive:zip-store")
        );
        assert_eq!(
            archive_tag(Some(ArchiveFormat::Rar), names).as_deref(),
            Some("archive:rar-store")
        );
    }

    #[test]
    fn loose_files_are_none() {
        let names = [
            "Movie.2026.1080p.mkv",
            "Movie.2026.1080p.nfo",
            "Sample/sample.mkv",
        ];
        assert_eq!(archive_tag(None, names).as_deref(), Some("archive:none"));
    }

    #[test]
    fn archives_pesto_did_not_create_get_no_tag() {
        for archive in [
            "Movie.rar",
            "Movie.part01.rar",
            "Movie.r00",
            "Movie.r123",
            "Movie.7z",
            "Movie.7z.001",
            "Movie.ZIP",
            "Movie.zip.002",
            "Movie.z01",
        ] {
            assert_eq!(
                archive_tag(None, ["Movie.nfo", archive]),
                None,
                "{archive} should be treated as a pre-existing archive"
            );
        }
    }

    #[test]
    fn look_alikes_are_not_archives() {
        for name in [
            "Movie.mp4",
            "Movie.r",
            "Movie.rare",
            "Movie.001",
            "Movie.mkv.001",
            "Movie.z1",
        ] {
            assert_eq!(
                archive_tag(None, [name]).as_deref(),
                Some("archive:none"),
                "{name} is not an archive"
            );
        }
    }

    #[test]
    fn nothing_posted_gets_no_tag() {
        assert_eq!(archive_tag(None, []), None);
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
