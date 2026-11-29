//! Archive inspection from local files (issue #229, part A).
//!
//! Reads only headers, never payload: the RAR block headers up to the end of
//! the first volume, the ZIP local header of the first entry, or the 7z start
//! header plus the metadata it points to. Every size read from the archive is
//! bounded before it is used, since the input may be hostile.
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use anyhow::{bail, ensure, Context, Result};
use sevenz_rust2::{Archive, Password};

use super::rar::{rar4, rar5, Reader};
use super::sevenz::validate_encoded_header;

const RAR4_SIGNATURE: &[u8] = b"Rar!\x1a\x07\x00";
const RAR5_SIGNATURE: &[u8] = b"Rar!\x1a\x07\x01\x00";
const SEVENZ_SIGNATURE: &[u8] = b"7z\xbc\xaf\x27\x1c";
const ZIP_SIGNATURE: &[u8] = b"PK\x03\x04";
/// Largest single header or 7z metadata block read into memory.
const MAX_HEADER: usize = 2 * 1024 * 1024;
/// Blocks walked per RAR volume before giving up (a real first volume has a
/// handful: main header, a few files, end).
const MAX_RAR_BLOCKS: usize = 4096;
/// 7z coder ids: Copy and AES-256 are byte-for-byte seekable; anything else
/// (LZMA, LZMA2, BCJ, Delta, PPMd…) means the payload must be decoded.
pub const SEVENZ_COPY: &[u8] = &[0];
pub const SEVENZ_AES: &[u8] = &[6, 0xf1, 7, 1];

/// Container family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveKind {
    Rar4,
    Rar5,
    SevenZip,
    Zip,
}

impl ArchiveKind {
    /// Family name used in the `archive:` NZB tag (`rar`, `7z`, `zip`).
    pub fn family(self) -> &'static str {
        match self {
            ArchiveKind::Rar4 | ArchiveKind::Rar5 => "rar",
            ArchiveKind::SevenZip => "7z",
            ArchiveKind::Zip => "zip",
        }
    }
}

/// What the headers say about one archive set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveInfo {
    pub kind: ArchiveKind,
    /// `Some(true)` when every inspected member is stored (no compression);
    /// `None` when the headers are encrypted and no usable password was given.
    pub stored: Option<bool>,
    pub encrypted_headers: bool,
    /// `None` when it cannot be told (encrypted headers without password).
    pub encrypted_data: Option<bool>,
    pub solid: Option<bool>,
}

impl ArchiveInfo {
    /// `archive:<family>-store`, `archive:<family>-compressed`, or
    /// `archive:<family>` when the mode is unknown. Never guesses.
    pub fn nzb_tag(&self) -> String {
        let family = self.kind.family();
        match self.stored {
            Some(true) => format!("archive:{family}-store"),
            Some(false) => format!("archive:{family}-compressed"),
            None => format!("archive:{family}"),
        }
    }
}

/// Inspect one archive set given its volumes in order (first volume first).
///
/// `password` decrypts 7z headers; RAR header decryption is left to penne,
/// so encrypted RAR headers report `stored: None`.
pub fn probe_volumes(volumes: &[PathBuf], password: Option<&str>) -> Result<ArchiveInfo> {
    let first = volumes.first().context("no archive volume given")?;
    let mut file = File::open(first).with_context(|| format!("opening {}", first.display()))?;
    let mut signature = [0u8; 8];
    let read = read_up_to(&mut file, &mut signature)?;
    let signature = &signature[..read];
    if signature.starts_with(RAR5_SIGNATURE) {
        probe_rar(&mut file, true)
    } else if signature.starts_with(RAR4_SIGNATURE) {
        probe_rar(&mut file, false)
    } else if signature.starts_with(SEVENZ_SIGNATURE) {
        let mut stream = Volumes::open(volumes)?;
        probe_7z(&mut stream, password)
    } else if signature.starts_with(ZIP_SIGNATURE) {
        probe_zip(&mut file)
    } else {
        bail!("{} is not a RAR, 7z or ZIP archive", first.display())
    }
}

fn probe_rar<R: Read + Seek>(file: &mut R, v5: bool) -> Result<ArchiveInfo> {
    let size = file.seek(SeekFrom::End(0))?;
    let mut offset: u64 = if v5 { 8 } else { 7 };
    let mut info = ArchiveInfo {
        kind: if v5 {
            ArchiveKind::Rar5
        } else {
            ArchiveKind::Rar4
        },
        stored: None,
        encrypted_headers: false,
        encrypted_data: None,
        solid: None,
    };
    let mut any_file = false;
    let mut all_stored = true;
    let mut any_encrypted = false;
    for _ in 0..MAX_RAR_BLOCKS {
        if offset >= size {
            break;
        }
        let bytes = read_rar_header(file, offset, size, v5)?;
        let h = if v5 { rar5(&bytes)? } else { rar4(&bytes)? };
        if h.solid {
            info.solid = Some(true);
        }
        if h.encrypted && h.name.is_none() && !any_file {
            // RAR5 archive encryption header / RAR4 main header with
            // encrypted blocks: everything after it needs the password.
            info.encrypted_headers = true;
            info.encrypted_data = Some(true);
            return Ok(info);
        }
        if h.end {
            break;
        }
        if h.name.is_some() {
            any_file = true;
            all_stored &= h.stored;
            any_encrypted |= h.encrypted;
        }
        let next = offset
            .checked_add(bytes.len() as u64)
            .and_then(|o| o.checked_add(h.packed))
            .context("RAR offset overflow")?;
        if next > size {
            // Member continues in the next volume; what we have is enough.
            break;
        }
        offset = next;
    }
    ensure!(any_file, "RAR volume has no file header");
    info.stored = Some(all_stored);
    info.encrypted_data = Some(any_encrypted);
    info.solid.get_or_insert(false);
    Ok(info)
}

fn read_rar_header<R: Read + Seek>(
    file: &mut R,
    offset: u64,
    size: u64,
    v5: bool,
) -> Result<Vec<u8>> {
    file.seek(SeekFrom::Start(offset))?;
    let mut initial = vec![0u8; (size - offset).min(16) as usize];
    file.read_exact(&mut initial)?;
    let length = if v5 {
        let mut r = Reader::new(&initial);
        r.take(4)?;
        let len = usize::try_from(r.vint()?).context("invalid RAR5 header size")?;
        r.position
            .checked_add(len)
            .context("RAR header size overflow")?
    } else {
        ensure!(initial.len() >= 7, "truncated RAR4 header");
        u16::from_le_bytes([initial[5], initial[6]]) as usize
    };
    ensure!(
        (7..=MAX_HEADER).contains(&length) && length as u64 <= size - offset,
        "invalid RAR header size"
    );
    let mut bytes = vec![0u8; length];
    file.seek(SeekFrom::Start(offset))?;
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn probe_zip<R: Read + Seek>(file: &mut R) -> Result<ArchiveInfo> {
    // Local file header: signature, version, flags (bit 0 = encrypted),
    // method (0 = stored). APPNOTE.TXT 4.3.7.
    let mut header = [0u8; 30];
    file.seek(SeekFrom::Start(0))?;
    file.read_exact(&mut header)
        .context("truncated ZIP local header")?;
    let flags = u16::from_le_bytes([header[6], header[7]]);
    let method = u16::from_le_bytes([header[8], header[9]]);
    Ok(ArchiveInfo {
        kind: ArchiveKind::Zip,
        stored: Some(method == 0),
        encrypted_headers: false,
        encrypted_data: Some(flags & 1 != 0),
        solid: Some(false),
    })
}

fn probe_7z<R: Read + Seek>(stream: &mut R, password: Option<&str>) -> Result<ArchiveInfo> {
    let size = stream.seek(SeekFrom::End(0))?;
    let mut start = [0u8; 32];
    stream.seek(SeekFrom::Start(0))?;
    stream
        .read_exact(&mut start)
        .context("truncated 7z start header")?;
    ensure!(
        crate::yenc::crc32(&start[12..]) == u32::from_le_bytes(start[8..12].try_into()?),
        "7z start header CRC mismatch"
    );
    let header_size = u64::from_le_bytes(start[20..28].try_into()?);
    let header_offset = 32u64
        .checked_add(u64::from_le_bytes(start[12..20].try_into()?))
        .context("7z header offset overflow")?;
    ensure!(
        header_size <= MAX_HEADER as u64
            && header_offset <= size
            && header_size <= size - header_offset,
        "7z header exceeds the inspection limit or the archive"
    );
    let mut header = vec![0u8; header_size as usize];
    stream.seek(SeekFrom::Start(header_offset))?;
    stream.read_exact(&mut header)?;
    validate_encoded_header(&header)?;
    let encrypted_headers = sevenz_header_is_encrypted(&header);

    stream.seek(SeekFrom::Start(0))?;
    let archive = match Archive::read(stream, &Password::from(password.unwrap_or(""))) {
        Ok(archive) => archive,
        Err(_) if encrypted_headers => {
            return Ok(ArchiveInfo {
                kind: ArchiveKind::SevenZip,
                stored: None,
                encrypted_headers: true,
                encrypted_data: None,
                solid: None,
            })
        }
        Err(e) => return Err(e).context("reading 7z metadata"),
    };
    let mut stored = true;
    let mut encrypted_data = false;
    for block in &archive.blocks {
        for coder in &block.coders {
            match coder.encoder_method_id() {
                SEVENZ_COPY => {}
                SEVENZ_AES => encrypted_data = true,
                _ => stored = false,
            }
        }
    }
    Ok(ArchiveInfo {
        kind: ArchiveKind::SevenZip,
        stored: Some(stored),
        encrypted_headers,
        encrypted_data: Some(encrypted_data),
        solid: Some(archive.is_solid),
    })
}

/// Encoded 7z header whose coders include AES (`-mhe=on`).
pub fn sevenz_header_is_encrypted(header: &[u8]) -> bool {
    header.first() == Some(&0x17) && header.windows(SEVENZ_AES.len()).any(|w| w == SEVENZ_AES)
}

fn read_up_to<R: Read>(reader: &mut R, buf: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match reader.read(&mut buf[filled..])? {
            0 => break,
            n => filled += n,
        }
    }
    Ok(filled)
}

/// Split 7z volumes (`.7z.001`, `.002`, …) read as one seekable stream.
struct Volumes {
    files: Vec<(File, u64)>,
    total: u64,
    position: u64,
}

impl Volumes {
    fn open(paths: &[PathBuf]) -> Result<Self> {
        let mut files = Vec::with_capacity(paths.len());
        let mut total = 0u64;
        for path in paths {
            let file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
            let len = file.metadata()?.len();
            total = total.checked_add(len).context("archive size overflow")?;
            files.push((file, len));
        }
        Ok(Self {
            files,
            total,
            position: 0,
        })
    }
}

impl Read for Volumes {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut base = 0u64;
        for (file, len) in &mut self.files {
            if self.position < base + *len {
                let inner = self.position - base;
                file.seek(SeekFrom::Start(inner))?;
                let want = buf.len().min((*len - inner) as usize);
                let n = file.read(&mut buf[..want])?;
                self.position += n as u64;
                return Ok(n);
            }
            base += *len;
        }
        Ok(0)
    }
}

impl Seek for Volumes {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let target = match from {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::Current(n) => self.position.checked_add_signed(n),
            SeekFrom::End(n) => self.total.checked_add_signed(n),
        }
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        self.position = target;
        Ok(target)
    }
}

/// Group posted files into archive sets, each with its volume paths in order
/// (first volume first). Files that are not archive volumes are ignored.
pub fn archive_sets<'a>(files: impl IntoIterator<Item = (&'a str, &'a Path)>) -> Vec<Vec<PathBuf>> {
    let mut sets: std::collections::BTreeMap<String, Vec<(u64, PathBuf)>> = Default::default();
    for (name, path) in files {
        if let Some((key, order)) = volume_key(name) {
            sets.entry(key)
                .or_default()
                .push((order, path.to_path_buf()));
        }
    }
    sets.into_values()
        .map(|mut volumes| {
            volumes.sort();
            volumes.into_iter().map(|(_, path)| path).collect()
        })
        .collect()
}

/// `(set key, order within the set)` for an archive volume name, or `None`
/// when the name is not an archive volume. Volumes of one set share the key.
pub fn volume_key(name: &str) -> Option<(String, u64)> {
    let lower = name.to_ascii_lowercase();
    let (stem, ext) = lower.rsplit_once('.')?;
    if ext == "rar" {
        if let Some((base, part)) = stem.rsplit_once(".part") {
            if let Ok(n) = part.parse::<u64>() {
                return Some((format!("rar:{base}"), n));
            }
        }
        return Some((format!("rar:{stem}"), 0));
    }
    if let Some(n) = numbered(ext, 'r', 2..=3) {
        return Some((format!("rar:{stem}"), n + 1));
    }
    if ext == "7z" {
        return Some((format!("7z:{stem}"), 0));
    }
    if ext == "zip" {
        // A split ZIP ends with `name.zip`; its first entry lives in `.z01`.
        return Some((format!("zip:{stem}"), u64::MAX));
    }
    if ext.len() == 3 && ext.bytes().all(|b| b.is_ascii_digit()) {
        let (base, inner) = stem.rsplit_once('.')?;
        if inner == "7z" || inner == "zip" {
            return Some((format!("{inner}:{base}"), ext.parse().ok()?));
        }
    }
    if let Some(n) = numbered(ext, 'z', 2..=2) {
        // Split ZIP: name.z01, name.z02, …, name.zip (the last one).
        return Some((format!("zip:{stem}"), n));
    }
    None
}

/// `rNN`/`zNN`-style extension with `digits` digits, as a number.
fn numbered(ext: &str, letter: char, digits: std::ops::RangeInclusive<usize>) -> Option<u64> {
    let rest = ext.strip_prefix(letter)?;
    (digits.contains(&rest.len()) && rest.bytes().all(|b| b.is_ascii_digit()))
        .then(|| rest.parse().ok())
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RAR5 volume: signature, one file header (`a.m`, 4 bytes) and the end
    /// header. CRCs are not checked when inspecting plain headers.
    fn rar5_volume(compressed: bool) -> Vec<u8> {
        let mut v = RAR5_SIGNATURE.to_vec();
        // CRC, size, type=file, flags=data, packed=4, file flags, unpacked=4,
        // attrs, compression info (0 = stored; 0x80 = method 1), OS, name.
        let compression: &[u8] = if compressed { &[0x80, 0x01] } else { &[0] };
        let mut body = vec![2, 2, 4, 0, 4, 0];
        body.extend_from_slice(compression);
        body.extend_from_slice(&[0, 3, b'a', b'.', b'm']);
        v.extend_from_slice(&[0, 0, 0, 0, body.len() as u8]);
        v.extend_from_slice(&body);
        v.extend_from_slice(b"DATA");
        v.extend_from_slice(&[0, 0, 0, 0, 2, 5, 0]); // end of archive
        v
    }

    fn zip_volume(method: u16, flags: u16) -> Vec<u8> {
        let mut v = ZIP_SIGNATURE.to_vec();
        v.extend_from_slice(&20u16.to_le_bytes()); // version needed
        v.extend_from_slice(&flags.to_le_bytes());
        v.extend_from_slice(&method.to_le_bytes());
        v.extend_from_slice(&[0; 18]); // time, date, crc, sizes
        v.extend_from_slice(&[1, 0, 0, 0]); // name length 1, extra 0
        v.push(b'a');
        v
    }

    fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn rar5_store_and_compressed() {
        let dir = tempfile::tempdir().unwrap();
        let store = write(dir.path(), "s.rar", &rar5_volume(false));
        let info = probe_volumes(&[store], None).unwrap();
        assert_eq!(info.kind, ArchiveKind::Rar5);
        assert_eq!(info.stored, Some(true));
        assert_eq!(info.nzb_tag(), "archive:rar-store");

        let compressed = write(dir.path(), "c.rar", &rar5_volume(true));
        let info = probe_volumes(&[compressed], None).unwrap();
        assert_eq!(info.stored, Some(false));
        assert_eq!(info.nzb_tag(), "archive:rar-compressed");
    }

    #[test]
    fn rar5_encrypted_headers_hide_the_mode() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = RAR5_SIGNATURE.to_vec();
        v.extend_from_slice(&[0, 0, 0, 0, 2, 4, 0]); // archive encryption header
        let path = write(dir.path(), "e.rar", &v);
        let info = probe_volumes(&[path], None).unwrap();
        assert!(info.encrypted_headers);
        assert_eq!(info.stored, None);
        assert_eq!(info.nzb_tag(), "archive:rar");
    }

    #[test]
    fn zip_methods() {
        let dir = tempfile::tempdir().unwrap();
        let stored = write(dir.path(), "s.zip", &zip_volume(0, 0));
        assert_eq!(
            probe_volumes(&[stored], None).unwrap().nzb_tag(),
            "archive:zip-store"
        );
        let deflate = write(dir.path(), "d.zip", &zip_volume(8, 1));
        let info = probe_volumes(&[deflate], None).unwrap();
        assert_eq!(info.nzb_tag(), "archive:zip-compressed");
        assert_eq!(info.encrypted_data, Some(true));
    }

    #[test]
    fn hostile_rar_header_sizes_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = RAR5_SIGNATURE.to_vec();
        // Header claims ~2^63 bytes.
        v.extend_from_slice(&[
            0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f,
        ]);
        let path = write(dir.path(), "h.rar", &v);
        assert!(probe_volumes(&[path], None).is_err());
        let garbage = write(dir.path(), "g.7z", b"7z\xbc\xaf\x27\x1cgarbage");
        assert!(probe_volumes(&[garbage], None).is_err());
    }

    #[test]
    fn volumes_group_and_order() {
        let p = Path::new;
        let sets = archive_sets([
            ("Show.part10.rar", p("10")),
            ("Show.part2.rar", p("2")),
            ("Show.part1.rar", p("1")),
            ("Old.r01", p("old-r01")),
            ("Old.rar", p("old-rar")),
            ("Old.r00", p("old-r00")),
            ("Pack.7z.002", p("7z-2")),
            ("Pack.7z.001", p("7z-1")),
            ("Split.zip", p("zip-last")),
            ("Split.z01", p("zip-1")),
            ("Movie.mkv", p("loose")),
        ]);
        let as_str = |set: &Vec<PathBuf>| {
            set.iter()
                .map(|x| x.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        let sets: Vec<Vec<String>> = sets.iter().map(as_str).collect();
        assert!(sets.contains(&vec!["1".into(), "2".into(), "10".into()]));
        assert!(sets.contains(&vec!["old-rar".into(), "old-r00".into(), "old-r01".into()]));
        assert!(sets.contains(&vec!["7z-1".into(), "7z-2".into()]));
        assert!(sets.contains(&vec!["zip-1".into(), "zip-last".into()]));
        assert_eq!(sets.len(), 4);
    }

    /// Real 7z archives from the `7z` CLI (skipped when it is not installed).
    #[test]
    fn sevenzip_store_compressed_and_encrypted_headers() {
        let Some(bin) = crate::compress::find_binary("7z") else {
            eprintln!("skipping: 7z not found in PATH");
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let input = write(dir.path(), "movie.mkv", &vec![0x41u8; 64 * 1024]);
        let make = |name: &str, extra: &[&str]| {
            let out = dir.path().join(name);
            let status = std::process::Command::new(&bin)
                .arg("a")
                .args(extra)
                .args(["-bd", "-y"])
                .arg(&out)
                .arg(&input)
                .stdout(std::process::Stdio::null())
                .status()
                .unwrap();
            assert!(status.success());
            out
        };
        let store = make("store.7z", &["-mx=0"]);
        assert_eq!(
            probe_volumes(&[store], None).unwrap().nzb_tag(),
            "archive:7z-store"
        );

        let compressed = make("lzma.7z", &["-mx=5"]);
        assert_eq!(
            probe_volumes(&[compressed], None).unwrap().nzb_tag(),
            "archive:7z-compressed"
        );

        let locked = make("locked.7z", &["-mx=0", "-psecret", "-mhe=on"]);
        let blind = probe_volumes(std::slice::from_ref(&locked), None).unwrap();
        assert!(blind.encrypted_headers);
        assert_eq!(blind.nzb_tag(), "archive:7z");
        let opened = probe_volumes(&[locked], Some("secret")).unwrap();
        assert_eq!(opened.nzb_tag(), "archive:7z-store");
        assert_eq!(opened.encrypted_data, Some(true));

        // Split volumes, as pesto itself writes with -v.
        let split = make("split.7z", &["-mx=0", "-v20k"]);
        let mut volumes: Vec<PathBuf> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| {
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("split.7z.")
            })
            .collect();
        volumes.sort();
        assert!(volumes.len() > 1, "expected split volumes");
        let _ = split;
        assert_eq!(
            probe_volumes(&volumes, None).unwrap().nzb_tag(),
            "archive:7z-store"
        );
    }
}
