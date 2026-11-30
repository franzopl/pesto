//! `penne archive-info`: how a release is packaged, from 1–3 articles (#230).
//!
//! Reports whether the payload is loose or archived, and for archives the
//! format, store vs compressed, solid, and header/data encryption. Only the
//! articles holding headers are fetched: the first one for RAR/ZIP, the
//! start header plus the metadata near the end for 7z. Uses the header
//! parsers shared with pesto (`pesto::archive`).
use std::collections::BTreeMap;

use anyhow::{ensure, Result};
use serde::Serialize;

use super::archive::{self, PasswordUse};
use super::sevenz::{self, Logical, Opened};
use crate::config::Config;
use crate::queue::DownloadQueue;
use crate::remote::{NntpSource, Remote, Source};
use pesto::archive::{ArchiveInfo, ArchiveKind, SEVENZ_AES, SEVENZ_COPY};

/// Inputs for one inspection.
#[derive(Clone)]
pub struct InfoOptions {
    /// Transfer budget in bytes, failed transfers included.
    pub max_bytes: u64,
    /// Archive password (flag first, then NZB metadata), resolved by the caller.
    pub password: Option<String>,
    /// Where `password` came from, for the report: `"flag"` or `"nzb"`.
    pub password_source: &'static str,
}

impl std::fmt::Debug for InfoOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InfoOptions")
            .field("max_bytes", &self.max_bytes)
            .field("has_password", &self.password.is_some())
            .finish()
    }
}

impl Default for InfoOptions {
    fn default() -> Self {
        Self {
            max_bytes: 4 * 1024 * 1024,
            password: None,
            password_source: "flag",
        }
    }
}

/// Stable JSON report of `penne archive-info`.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct ArchiveReport {
    /// `none`, `rar4`, `rar5`, `7z`, `zip` or `unknown`.
    pub format: &'static str,
    /// `true` store, `false` compressed, `null` unknown (or no archive).
    pub stored: Option<bool>,
    pub solid: Option<bool>,
    pub encrypted_headers: bool,
    pub encrypted_data: Option<bool>,
    /// `none`, `flag`, `nzb` or `wrong`.
    pub password_used: &'static str,
    /// NZB file name of the inspected (first) volume.
    pub file: Option<String>,
    pub volumes: usize,
    pub multi_volume: bool,
    pub fetched_articles: usize,
    pub downloaded_bytes: u64,
    /// `filename` (no network) or `header`.
    pub confidence: &'static str,
    pub notes: Vec<String>,
}

impl ArchiveReport {
    fn bare(format: &'static str, confidence: &'static str) -> Self {
        Self {
            format,
            stored: None,
            solid: None,
            encrypted_headers: false,
            encrypted_data: None,
            password_used: "none",
            file: None,
            volumes: 0,
            multi_volume: false,
            fetched_articles: 0,
            downloaded_bytes: 0,
            confidence,
            notes: Vec::new(),
        }
    }
}

/// Inspect the release described by `queue` over NNTP.
pub async fn archive_info(
    queue: &DownloadQueue,
    config: &Config,
    options: &InfoOptions,
) -> Result<ArchiveReport> {
    ensure!(
        options.max_bytes > 0,
        "--max-bytes must be greater than zero"
    );
    ensure!(
        !config.server_tiers.is_empty(),
        "no news servers configured"
    );
    let source = NntpSource::new(config.clone(), options.max_bytes);
    let mut remote = Remote::new(queue.files.clone(), source);
    let result = inspect(&mut remote, options).await;
    remote.source.close().await;
    result
}

pub(super) async fn inspect<S: Source>(
    remote: &mut Remote<S>,
    options: &InfoOptions,
) -> Result<ArchiveReport> {
    let names: Vec<String> = remote.files.iter().map(|f| f.name.clone()).collect();
    let sizes: Vec<u64> = remote
        .files
        .iter()
        .map(|f| {
            f.segments
                .iter()
                .map(|s| s.bytes)
                .fold(0u64, u64::saturating_add)
        })
        .collect();

    let mut sets: BTreeMap<String, Vec<(u64, usize)>> = BTreeMap::new();
    for (index, name) in names.iter().enumerate() {
        if let Some((key, order)) = pesto::archive::volume_key(name) {
            sets.entry(key).or_default().push((order, index));
        }
    }
    let mut notes = Vec::new();
    let volumes: Vec<usize> = if let Some(set) = sets
        .into_values()
        .max_by_key(|set| set.iter().map(|(_, i)| sizes[*i]).sum::<u64>())
    {
        let mut set = set;
        set.sort_unstable();
        set.into_iter().map(|(_, index)| index).collect()
    } else {
        // No archive by name. Loose content needs no network; anything else
        // (obfuscated names) is sniffed by signature on the largest file.
        let payload: Vec<usize> = (0..names.len())
            .filter(|&i| !is_auxiliary(&names[i]))
            .collect();
        if !payload.is_empty() && payload.iter().all(|&i| is_content(&names[i])) {
            return Ok(ArchiveReport::bare("none", "filename"));
        }
        let Some(&largest) = payload
            .iter()
            .max_by_key(|&&i| (sizes[i], std::cmp::Reverse(i)))
        else {
            return Ok(ArchiveReport::bare("unknown", "filename"));
        };
        notes.push("file names are obfuscated; inspected the largest file only".to_string());
        vec![largest]
    };

    let first = volumes[0];
    let size = remote.size(first).await?;
    let signature = remote.read(first, 0, size.min(8) as usize).await?;
    let mut report = ArchiveReport::bare("unknown", "header");
    report.file = Some(names[first].clone());
    report.volumes = volumes.len();
    report.multi_volume = volumes.len() > 1;
    report.notes = notes;

    let password = options.password.as_deref();
    let mut usage = PasswordUse::NotNeeded;
    let info: Option<ArchiveInfo> = if signature.starts_with(b"Rar!\x1a\x07") {
        let (info, used) = archive::info(remote, first, password).await?;
        usage = used;
        Some(info)
    } else if signature.starts_with(b"7z\xbc\xaf\x27\x1c") {
        let logical = Logical::new(remote, &volumes).await?;
        Some(match sevenz::open(remote, &logical, password).await? {
            Opened::Archive {
                archive,
                encrypted_headers,
            } => {
                let (mut stored, mut encrypted) = (true, false);
                for coder in archive.blocks.iter().flat_map(|b| &b.coders) {
                    match coder.encoder_method_id() {
                        SEVENZ_COPY => {}
                        SEVENZ_AES => encrypted = true,
                        _ => stored = false,
                    }
                }
                if password.is_some() && (encrypted || encrypted_headers) {
                    usage = PasswordUse::Used;
                }
                ArchiveInfo {
                    kind: ArchiveKind::SevenZip,
                    stored: Some(stored),
                    encrypted_headers,
                    encrypted_data: Some(encrypted),
                    solid: Some(archive.is_solid),
                }
            }
            Opened::Locked { password_rejected } => {
                usage = if password_rejected {
                    PasswordUse::Rejected
                } else {
                    PasswordUse::Missing
                };
                ArchiveInfo {
                    kind: ArchiveKind::SevenZip,
                    stored: None,
                    encrypted_headers: true,
                    encrypted_data: None,
                    solid: None,
                }
            }
        })
    } else if signature.starts_with(b"PK\x03\x04") {
        let header = remote.read(first, 0, size.min(30) as usize).await?;
        ensure!(header.len() == 30, "truncated ZIP local header");
        let flags = u16::from_le_bytes([header[6], header[7]]);
        let method = u16::from_le_bytes([header[8], header[9]]);
        Some(ArchiveInfo {
            kind: ArchiveKind::Zip,
            stored: Some(method == 0),
            encrypted_headers: false,
            encrypted_data: Some(flags & 1 != 0),
            solid: Some(false),
        })
    } else {
        None
    };

    match info {
        Some(info) => {
            report.format = match info.kind {
                ArchiveKind::Rar4 => "rar4",
                ArchiveKind::Rar5 => "rar5",
                ArchiveKind::SevenZip => "7z",
                ArchiveKind::Zip => "zip",
            };
            report.stored = info.stored;
            report.solid = info.solid;
            report.encrypted_headers = info.encrypted_headers;
            report.encrypted_data = info.encrypted_data;
        }
        // Named like an archive but no signature: not what it claims to be.
        None if report.notes.is_empty() => {
            report
                .notes
                .push("archive-named file has no RAR/7z/ZIP signature".into());
        }
        // Obfuscated and no archive signature: loose media when the file
        // opens with a media container signature (a middle volume of a split
        // archive starts mid-stream, not at a container header). Anything
        // else could be such a middle volume, so `none` is not claimed.
        None => {
            let head = remote
                .read(first, 0, size.min(MEDIA_SNIFF_BYTES) as usize)
                .await?;
            if let Some(container) = media_container(&head) {
                report.format = "none";
                report.notes.push(format!("loose {container} by signature"));
            }
        }
    }
    report.password_used = match usage {
        PasswordUse::Used => options.password_source,
        PasswordUse::Rejected => "wrong",
        PasswordUse::NotNeeded | PasswordUse::Missing => "none",
    };
    if usage == PasswordUse::Missing {
        report
            .notes
            .push("headers are encrypted; pass --password to read the mode".into());
    }
    let (downloaded_bytes, fetched_articles) = remote.source.stats();
    report.downloaded_bytes = downloaded_bytes;
    report.fetched_articles = fetched_articles;
    Ok(report)
}

/// Bytes read to sniff a media container: three MPEG-TS packets.
const MEDIA_SNIFF_BYTES: u64 = 3 * 188 + 1;

/// Media container named by the file's opening bytes, if any.
fn media_container(head: &[u8]) -> Option<&'static str> {
    let at = |offset: usize, magic: &[u8]| head.get(offset..offset + magic.len()) == Some(magic);
    let packets =
        |start: usize, stride: usize| (0..3).all(|i| head.get(start + i * stride) == Some(&0x47));
    if at(0, b"\x1a\x45\xdf\xa3") {
        Some("Matroska")
    } else if at(4, b"ftyp") {
        Some("MP4")
    } else if at(0, b"RIFF") && at(8, b"AVI ") {
        Some("AVI")
    } else if at(0, b"\x00\x00\x01\xba") {
        Some("MPEG-PS")
    } else if packets(0, 188) {
        Some("MPEG-TS")
    } else if packets(4, 192) {
        Some("M2TS")
    } else {
        None
    }
}

fn extension(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default()
}

/// Files that never carry the release payload.
fn is_auxiliary(name: &str) -> bool {
    matches!(
        extension(name).as_str(),
        "par2"
            | "nfo"
            | "sfv"
            | "srr"
            | "nzb"
            | "txt"
            | "md5"
            | "url"
            | "jpg"
            | "jpeg"
            | "png"
            | "gif"
            | "webp"
    )
}

/// Payload that, posted loose, is the release itself.
fn is_content(name: &str) -> bool {
    super::is_media_name(name)
        || matches!(
            extension(name).as_str(),
            "iso"
                | "img"
                | "bin"
                | "srt"
                | "sub"
                | "idx"
                | "ass"
                | "m4b"
                | "epub"
                | "mobi"
                | "azw3"
                | "fb2"
                | "pdf"
                | "cbr"
                | "cbz"
        )
}
