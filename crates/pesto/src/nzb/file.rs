//! Writing `.nzb` files without damaging other names of the same file.
//!
//! A generated NZB usually exists under several names at once: the canonical
//! copy in the config directory, the `history_dir` copy and the user's `--out`
//! path are hard links to one inode. Truncating any of them in place
//! (`fs::write`, `fs::copy`) would therefore replace the content of all of
//! them, so an existing file must be *replaced*, never written through.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// `dir/stem.nzb` for `n == 0`, then `dir/stem-1.nzb`, `dir/stem-2.nzb`, …
fn numbered(path: &Path, n: u32) -> PathBuf {
    if n == 0 {
        return path.to_path_buf();
    }
    let mut name = path.file_stem().unwrap_or_default().to_os_string();
    name.push(format!("-{n}"));
    if let Some(ext) = path.extension() {
        name.push(".");
        name.push(ext);
    }
    path.with_file_name(name)
}

/// Run `create` on `path`, moving on to a `-N` suffixed name for as long as it
/// reports that the name is taken. Returns the name that was created.
pub(crate) fn create_unique(
    path: &Path,
    mut create: impl FnMut(&Path) -> io::Result<()>,
) -> io::Result<PathBuf> {
    let mut n = 0;
    loop {
        let candidate = numbered(path, n);
        match create(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(e),
        }
    }
}

fn create_new(path: &Path, content: &[u8]) -> io::Result<()> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?
        .write_all(content)
}

/// Write `content` to a new file at `path`, or at a `-N` suffixed name when
/// `path` is taken. Never touches an existing file; returns the path used.
pub fn write_unique(path: &Path, content: &[u8]) -> io::Result<PathBuf> {
    create_unique(path, |candidate| create_new(candidate, content))
}

/// Write `content` to `path`, replacing an existing file.
///
/// Other hard links to a replaced file keep their old content.
pub fn write_file(path: &Path, content: &[u8]) -> io::Result<()> {
    // Replace what a symlink points to, not the symlink itself.
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let permissions = match fs::metadata(&target) {
        Ok(meta) if meta.is_file() => meta.permissions(),
        // Nothing to preserve, or a device/pipe that cannot be replaced.
        _ => return fs::write(&target, content),
    };

    let mut staged_name = std::ffi::OsString::from(".");
    staged_name.push(target.file_name().unwrap_or_default());
    staged_name.push(".tmp");
    let staged = write_unique(&target.with_file_name(staged_name), content)?;
    let replaced =
        fs::set_permissions(&staged, permissions).and_then(|()| fs::rename(&staged, &target));
    if replaced.is_err() {
        let _ = fs::remove_file(&staged);
    }
    replaced
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_file_leaves_other_hard_links_alone() {
        let tmp = tempfile::tempdir().unwrap();
        let archive = tmp.path().join("archive.nzb");
        let out = tmp.path().join("out.nzb");
        fs::write(&archive, b"first").unwrap();
        fs::hard_link(&archive, &out).unwrap();

        write_file(&out, b"second").unwrap();

        assert_eq!(fs::read(&out).unwrap(), b"second");
        assert_eq!(fs::read(&archive).unwrap(), b"first");
        // The staging file is gone.
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 2);
    }

    #[test]
    fn write_file_creates_a_missing_file() {
        let tmp = tempfile::tempdir().unwrap();
        let out = tmp.path().join("out.nzb");
        write_file(&out, b"new").unwrap();
        assert_eq!(fs::read(&out).unwrap(), b"new");
    }

    #[cfg(unix)]
    #[test]
    fn write_file_keeps_a_symlink_and_replaces_its_target() {
        let tmp = tempfile::tempdir().unwrap();
        let target = tmp.path().join("target.nzb");
        let link = tmp.path().join("link.nzb");
        fs::write(&target, b"old").unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();

        write_file(&link, b"new").unwrap();

        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(fs::read(&target).unwrap(), b"new");
    }

    #[test]
    fn write_unique_never_overwrites() {
        let tmp = tempfile::tempdir().unwrap();
        // A dotted release name must not be mistaken for an extension.
        let path = tmp.path().join("20260101T000000Z_Show.S01.1080p.nzb");
        assert_eq!(write_unique(&path, b"a").unwrap(), path);
        let second = write_unique(&path, b"b").unwrap();
        assert_eq!(
            second,
            tmp.path().join("20260101T000000Z_Show.S01.1080p-1.nzb")
        );
        assert_eq!(fs::read(&path).unwrap(), b"a");
        assert_eq!(fs::read(&second).unwrap(), b"b");
    }
}
