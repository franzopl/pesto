//! Stored RAR byte mapping, including AES-protected headers and media.
use super::is_media_name;
use crate::remote::{Remote, Source};
use anyhow::{bail, ensure, Result};
pub(super) use pesto::archive::Reader;
use pesto::archive::{rar4, rar5};

#[derive(Debug)]
pub(super) struct Span {
    pub file: usize,
    pub offset: u64,
    pub size: u64,
    pub crypto: Option<super::crypto::Crypto>,
    pub plaintext_offset: u64,
    pub cbc_previous: Option<(usize, u64)>,
}

#[derive(Clone)]
pub(super) struct Secret(pub String);
impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[redacted]")
    }
}

#[derive(Debug)]
pub(super) struct Media {
    pub name: String,
    pub spans: Vec<Span>,
    pub expected_size: Option<u64>,
    pub volumes: Vec<usize>,
    pub password: Option<Secret>,
}

impl Media {
    pub fn size(&self) -> u64 {
        self.expected_size
            .unwrap_or_else(|| self.spans.iter().map(|s| s.size).sum())
    }

    pub async fn read<S: Source>(
        &mut self,
        remote: &mut Remote<S>,
        offset: u64,
        length: usize,
    ) -> Result<Vec<u8>> {
        ensure!(
            offset <= self.size() && length as u64 <= self.size() - offset,
            "range outside media"
        );
        let mapped: u64 = self.spans.iter().map(|s| s.size).sum();
        if offset + length as u64 > mapped && !self.volumes.is_empty() {
            // Only inspect continuation headers if MediaInfo needs a range beyond
            // the first volume. Most MKVs stop after the very first article.
            *self = rar(
                remote,
                &self.volumes,
                false,
                self.password.as_ref().map(|p| p.0.as_str()),
            )
            .await?;
        }
        let mut base = 0;
        let mut position = offset;
        let mut output = Vec::with_capacity(length);
        for span in &self.spans {
            if position < base + span.size && output.len() < length {
                let start = position.saturating_sub(base);
                let count = (length - output.len()).min((span.size - start) as usize);
                let bytes = if let Some(cipher) = &span.crypto {
                    let mut cipher = cipher.clone();
                    if span.plaintext_offset + start < 16 {
                        if let Some((file, offset)) = span.cbc_previous {
                            cipher.iv =
                                remote.read(file, offset, 16).await?.as_slice().try_into()?;
                        }
                    }
                    cipher
                        .read(
                            remote,
                            span.file,
                            span.offset,
                            span.plaintext_offset + start,
                            count,
                        )
                        .await?
                } else {
                    remote.read(span.file, span.offset + start, count).await?
                };
                output.extend(bytes);
                position += count as u64;
            }
            base += span.size;
        }
        ensure!(
            output.len() == length,
            "missing archive volume or media range"
        );
        Ok(output)
    }
}

// Encrypted headers carry either an 8-byte RAR4 salt or a 16-byte RAR5 IV,
// followed by CBC blocks. Header CRCs authenticate the password/decoded layout.
async fn read_header<S: Source>(
    remote: &mut Remote<S>,
    file: usize,
    offset: u64,
    v5: bool,
    header_cipher: Option<&super::crypto::Crypto>,
    v4_encrypted: bool,
    password: Option<&str>,
) -> Result<(Vec<u8>, usize)> {
    let size = remote.size(file).await?;
    let (cipher, prefix) = if v4_encrypted {
        let salt = remote.read(file, offset, 8).await?;
        (
            Some(super::crypto::rar4(Some(salt.as_slice().try_into()?), password).await?),
            8,
        )
    } else if let Some(cipher) = header_cipher {
        let mut cipher = cipher.clone();
        cipher.iv = remote.read(file, offset, 16).await?.as_slice().try_into()?;
        (Some(cipher), 16)
    } else {
        (None, 0)
    };
    let start = offset
        .checked_add(prefix)
        .ok_or_else(|| anyhow::anyhow!("RAR header offset overflow"))?;
    let mut initial = remote
        .read(
            file,
            start,
            if cipher.is_some() {
                16
            } else {
                (size - start).min(16) as usize
            },
        )
        .await?;
    if let Some(cipher) = &cipher {
        cipher.decrypt(&mut initial, cipher.iv)?;
        if !v5 {
            ensure!(
                (0x73..=0x7b).contains(&initial[2]),
                "incorrect archive password or corrupt encrypted RAR header"
            );
        }
    }
    let length = if v5 {
        let mut r = Reader::new(&initial);
        r.take(4)?;
        let len =
            usize::try_from(r.vint()?).map_err(|_| anyhow::anyhow!("invalid RAR5 header size"))?;
        r.position
            .checked_add(len)
            .ok_or_else(|| anyhow::anyhow!("RAR header size overflow"))?
    } else {
        ensure!(initial.len() >= 7, "truncated RAR4 header");
        u16::from_le_bytes([initial[5], initial[6]]) as usize
    };
    ensure!(
        (7..=2 * 1024 * 1024).contains(&length),
        "invalid RAR header size (incorrect password or corrupt archive)"
    );
    let wire_length = if cipher.is_some() {
        length.div_ceil(16) * 16
    } else {
        length
    };
    ensure!(
        wire_length as u64 <= size - start,
        "RAR header exceeds volume (incorrect password or corrupt archive)"
    );
    let mut bytes = remote.read(file, start, wire_length).await?;
    if let Some(cipher) = &cipher {
        cipher.decrypt(&mut bytes, cipher.iv)?;
        bytes.truncate(length);
        let crc_matches = if v5 {
            pesto::yenc::crc32(&bytes[4..]) == u32::from_le_bytes(bytes[..4].try_into()?)
        } else {
            pesto::yenc::crc32(&bytes[2..]) as u16 == u16::from_le_bytes(bytes[..2].try_into()?)
        };
        ensure!(
            crc_matches,
            "incorrect archive password or corrupt encrypted RAR header"
        );
    }
    Ok((bytes, wire_length + prefix as usize))
}

pub(super) async fn rar<S: Source>(
    remote: &mut Remote<S>,
    volumes: &[usize],
    lazy: bool,
    password: Option<&str>,
) -> Result<Media> {
    let mut media: Option<Media> = None;
    for &file in volumes {
        let size = remote.size(file).await?;
        let signature = remote.read(file, 0, 8.min(size as usize)).await?;
        let v5 = signature.starts_with(b"Rar!\x1a\x07\x01\x00");
        ensure!(
            v5 || signature.starts_with(b"Rar!\x1a\x07\x00"),
            "invalid RAR volume signature"
        );
        let mut offset = if v5 { 8 } else { 7 };
        let mut header_crypto = None;
        let mut encrypted_v4_headers = false;
        while offset < size {
            let (bytes, wire_length) = read_header(
                remote,
                file,
                offset,
                v5,
                header_crypto.as_ref(),
                encrypted_v4_headers,
                password,
            )
            .await?;
            let h = if v5 { rar5(&bytes)? } else { rar4(&bytes)? };
            if h.encrypted && h.name.is_none() {
                super::crypto::password(password)?;
                if v5 {
                    header_crypto = Some(
                        super::crypto::rar5(
                            h.encryption_record.as_deref().ok_or_else(|| {
                                anyhow::anyhow!("missing RAR5 encryption parameters")
                            })?,
                            password,
                            false,
                        )
                        .await?,
                    );
                } else {
                    encrypted_v4_headers = true;
                }
                offset += wire_length as u64;
                continue;
            }
            if h.end {
                break;
            }
            let data_offset = offset
                .checked_add(wire_length as u64)
                .ok_or_else(|| anyhow::anyhow!("RAR offset overflow"))?;
            let next = data_offset
                .checked_add(h.packed)
                .ok_or_else(|| anyhow::anyhow!("RAR data size overflow"))?;
            ensure!(next <= size, "RAR member exceeds volume size");
            if let Some(name) = h.name {
                let wanted = media
                    .as_ref()
                    .map_or_else(|| is_media_name(&name), |m| m.name == name);
                if wanted {
                    ensure!(h.stored, "RAR media member is compressed; partial MediaInfo extraction is unavailable");
                    ensure!(
                        h.before == media.is_some(),
                        "missing or out-of-order RAR media volume"
                    );
                    let m = media.get_or_insert_with(|| Media {
                        name,
                        spans: vec![],
                        expected_size: h.unpacked,
                        volumes: volumes.to_vec(),
                        password: password.map(|p| Secret(p.to_owned())),
                    });
                    let cipher = if h.encrypted {
                        if v5 {
                            Some(
                                super::crypto::rar5(
                                    h.encryption_record.as_deref().ok_or_else(|| {
                                        anyhow::anyhow!("missing RAR5 file encryption parameters")
                                    })?,
                                    password,
                                    true,
                                )
                                .await?,
                            )
                        } else {
                            Some(super::crypto::rar4(h.salt, password).await?)
                        }
                    } else {
                        None
                    };
                    let cbc_previous = if h.before && cipher.is_some() {
                        let previous = m
                            .spans
                            .last()
                            .ok_or_else(|| anyhow::anyhow!("missing encrypted RAR continuation"))?;
                        ensure!(
                            previous.crypto.is_some()
                                && previous.size >= 16
                                && previous.size.is_multiple_of(16),
                            "unaligned encrypted RAR volume"
                        );
                        Some((previous.file, previous.offset + previous.size - 16))
                    } else {
                        None
                    };
                    let mapped: u64 = m.spans.iter().map(|s| s.size).sum();
                    let logical_size = if cipher.is_some() && !h.after {
                        m.size()
                            .checked_sub(mapped)
                            .ok_or_else(|| anyhow::anyhow!("invalid encrypted RAR unpacked size"))?
                    } else {
                        h.packed
                    };
                    ensure!(
                        logical_size <= h.packed && h.packed - logical_size < 16,
                        "invalid RAR encrypted padding"
                    );
                    m.spans.push(Span {
                        file,
                        offset: data_offset,
                        size: logical_size,
                        crypto: cipher,
                        plaintext_offset: 0,
                        cbc_previous,
                    });
                    if !h.after {
                        let mut complete = media.expect("inserted above");
                        let mapped: u64 = complete.spans.iter().map(|s| s.size).sum();
                        if let Some(expected) = complete.expected_size {
                            ensure!(
                                mapped == expected,
                                "RAR unpacked size does not match media volumes"
                            );
                        }
                        complete.expected_size = None;
                        complete.volumes.clear();
                        return Ok(complete);
                    }
                    if lazy && m.expected_size.is_some() {
                        ensure!(m.size() >= h.packed, "invalid RAR unpacked size");
                        return Ok(media.expect("inserted above"));
                    }
                    break;
                }
                ensure!(media.is_none(), "RAR continuation member name mismatch");
            }
            offset = next;
        }
    }
    if media.is_some() {
        bail!("missing final RAR media volume");
    }
    bail!("RAR archive does not contain a supported media file")
}

/// How the archive password was used while inspecting headers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PasswordUse {
    NotNeeded,
    Used,
    Missing,
    Rejected,
}

/// Walk the block headers of one RAR volume and report its packaging
/// (`penne archive-info`, #230). Encrypted headers are decrypted with
/// `password`; without one (or with a wrong one) the mode stays unknown.
pub(super) async fn info<S: Source>(
    remote: &mut Remote<S>,
    file: usize,
    password: Option<&str>,
) -> Result<(pesto::archive::ArchiveInfo, PasswordUse)> {
    use pesto::archive::{ArchiveInfo, ArchiveKind};
    let size = remote.size(file).await?;
    let signature = remote.read(file, 0, 8.min(size as usize)).await?;
    let v5 = signature.starts_with(b"Rar!\x1a\x07\x01\x00");
    ensure!(
        v5 || signature.starts_with(b"Rar!\x1a\x07\x00"),
        "invalid RAR volume signature"
    );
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
    let mut usage = PasswordUse::NotNeeded;
    let mut offset = if v5 { 8 } else { 7 };
    let mut header_crypto = None;
    let mut encrypted_v4_headers = false;
    let (mut any_file, mut all_stored, mut any_encrypted) = (false, true, false);
    for _ in 0..4096 {
        if offset >= size {
            break;
        }
        let read = read_header(
            remote,
            file,
            offset,
            v5,
            header_crypto.as_ref(),
            encrypted_v4_headers,
            password,
        )
        .await;
        let (bytes, wire_length) = match read {
            Ok(read) => read,
            // Header CRC failed right after switching to encrypted headers.
            Err(_) if usage == PasswordUse::Used && !any_file => {
                return Ok((info, PasswordUse::Rejected));
            }
            Err(e) => return Err(e),
        };
        let h = if v5 { rar5(&bytes)? } else { rar4(&bytes)? };
        if h.solid {
            info.solid = Some(true);
        }
        if h.encrypted && h.name.is_none() && !any_file && usage == PasswordUse::NotNeeded {
            info.encrypted_headers = true;
            info.encrypted_data = Some(true);
            let Some(value) = password else {
                return Ok((info, PasswordUse::Missing));
            };
            if v5 {
                let record = h
                    .encryption_record
                    .as_deref()
                    .ok_or_else(|| anyhow::anyhow!("missing RAR5 encryption parameters"))?;
                header_crypto = Some(super::crypto::rar5(record, Some(value), false).await?);
            } else {
                encrypted_v4_headers = true;
            }
            usage = PasswordUse::Used;
            offset += wire_length as u64;
            continue;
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
            .checked_add(wire_length as u64)
            .and_then(|o| o.checked_add(h.packed))
            .ok_or_else(|| anyhow::anyhow!("RAR offset overflow"))?;
        if next > size {
            break; // member continues in the next volume
        }
        offset = next;
    }
    ensure!(any_file, "RAR volume has no file header");
    info.stored = Some(all_stored);
    info.encrypted_data = Some(info.encrypted_headers || any_encrypted);
    info.solid.get_or_insert(false);
    Ok((info, usage))
}
