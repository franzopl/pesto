//! Parse 7z metadata with the maintained 7z decoder, then map stored media
//! directly onto Copy/AES streams. Compressed payloads remain unsupported.
use super::{
    archive::{Media, Span},
    crypto, is_media_name,
};
use crate::remote::{Remote, Source};
use anyhow::{ensure, Context, Result};
use pesto::archive::validate_encoded_header;
use sevenz_rust2::{Archive, Password};
use std::{
    collections::BTreeMap,
    io::{self, Read, Seek, SeekFrom},
};

/// A synchronous parser can request an uncached range but never receives
/// fabricated zero bytes. The async caller fetches it and retries parsing.
struct HeaderReader {
    size: u64,
    position: u64,
    chunks: BTreeMap<u64, Vec<u8>>,
    missing: Option<(u64, usize)>,
}
impl Read for HeaderReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() || self.position >= self.size {
            return Ok(0);
        }
        if let Some((&start, data)) = self.chunks.range(..=self.position).next_back() {
            let index = (self.position - start) as usize;
            if index < data.len() {
                let count = buf.len().min(data.len() - index);
                buf[..count].copy_from_slice(&data[index..index + count]);
                self.position += count as u64;
                return Ok(count);
            }
        }
        self.missing = Some((
            self.position,
            (self.size - self.position).min(64 * 1024) as usize,
        ));
        Err(io::Error::from(io::ErrorKind::WouldBlock))
    }
}
impl Seek for HeaderReader {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let position = match from {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::Current(n) => self.position.checked_add_signed(n),
            SeekFrom::End(n) => self.size.checked_add_signed(n),
        }
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        if position > self.size {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        self.position = position;
        Ok(position)
    }
}

/// Logical byte space of one 7z archive, possibly split into `.7z.NNN`
/// volumes. 7-Zip cuts volumes at a fixed size, so the first and last
/// volume sizes are enough to map every offset (two size probes, not one
/// per volume).
pub(super) struct Logical {
    files: Vec<usize>,
    first: u64,
    size: u64,
}

impl Logical {
    pub(super) async fn new<S: Source>(remote: &mut Remote<S>, files: &[usize]) -> Result<Self> {
        let first_file = *files.first().context("no 7z volume")?;
        let first = remote.size(first_file).await?;
        let size = if files.len() == 1 {
            first
        } else {
            let last = remote.size(*files.last().expect("non-empty")).await?;
            ensure!(last <= first, "7z volume sizes are not a fixed split");
            first
                .checked_mul(files.len() as u64 - 1)
                .and_then(|n| n.checked_add(last))
                .context("7z volume size overflow")?
        };
        Ok(Self {
            files: files.to_vec(),
            first,
            size,
        })
    }

    pub(super) fn size(&self) -> u64 {
        self.size
    }

    pub(super) async fn read<S: Source>(
        &self,
        remote: &mut Remote<S>,
        offset: u64,
        length: usize,
    ) -> Result<Vec<u8>> {
        ensure!(
            offset <= self.size && length as u64 <= self.size - offset,
            "range outside 7z archive"
        );
        let mut output = Vec::with_capacity(length);
        let mut position = offset;
        while output.len() < length {
            let index = (position / self.first) as usize;
            let file = *self.files.get(index).context("7z volume missing")?;
            let inner = position - index as u64 * self.first;
            let count = (length - output.len()).min((self.first - inner) as usize);
            output.extend(remote.read(file, inner, count).await?);
            position += count as u64;
        }
        Ok(output)
    }
}

/// Why 7z metadata could not be opened, when that is a result rather than a
/// failure: encrypted headers without a usable password.
pub(super) enum Opened {
    Archive {
        archive: Box<Archive>,
        /// Metadata was AES-encrypted (`-mhe`) and `password` opened it.
        encrypted_headers: bool,
    },
    /// `-mhe` headers and no password, or the given one is wrong.
    Locked { password_rejected: bool },
}

/// Read 7z metadata (start header, then the header it points to) with
/// bounded remote reads, decrypting it with `password` when needed.
pub(super) async fn open<S: Source>(
    remote: &mut Remote<S>,
    archive: &Logical,
    password: Option<&str>,
) -> Result<Opened> {
    let size = archive.size();
    let start = archive.read(remote, 0, 32).await?;
    ensure!(
        start.starts_with(b"7z\xbc\xaf\x27\x1c"),
        "invalid 7z signature"
    );
    ensure!(
        pesto::yenc::crc32(&start[12..]) == u32::from_le_bytes(start[8..12].try_into()?),
        "7z start header CRC mismatch"
    );
    let header_size = u64::from_le_bytes(start[20..28].try_into()?);
    ensure!(
        header_size <= 2 * 1024 * 1024,
        "7z header exceeds partial inspection limit"
    );
    let header_offset = 32u64
        .checked_add(u64::from_le_bytes(start[12..20].try_into()?))
        .context("7z header offset overflow")?;
    ensure!(
        header_offset <= size && header_size <= size - header_offset,
        "7z header exceeds archive size"
    );
    let header = archive
        .read(remote, header_offset, header_size as usize)
        .await?;
    ensure!(
        pesto::yenc::crc32(&header) == u32::from_le_bytes(start[28..32].try_into()?),
        "7z next header CRC mismatch"
    );
    validate_encoded_header(&header)?;
    let encrypted_headers = pesto::archive::sevenz_header_is_encrypted(&header);
    let mut reader = HeaderReader {
        size,
        position: 0,
        chunks: BTreeMap::from([(0, start), (header_offset, header)]),
        missing: None,
    };
    loop {
        let key = Password::from(password.unwrap_or(""));
        let (result, mut returned) = tokio::task::spawn_blocking(move || {
            reader.position = 0;
            reader.missing = None;
            let result = Archive::read(&mut reader, &key);
            (result, reader)
        })
        .await
        .context("7z metadata parser task failed")?;
        if let Some((offset, length)) = returned.missing {
            let cached: usize = returned.chunks.values().map(Vec::len).sum();
            ensure!(
                cached + length <= 4 * 1024 * 1024,
                "7z metadata exceeds partial inspection limit"
            );
            returned
                .chunks
                .insert(offset, archive.read(remote, offset, length).await?);
            reader = returned;
            continue;
        }
        return match result {
            Ok(opened) => Ok(Opened::Archive {
                archive: Box::new(opened),
                encrypted_headers,
            }),
            Err(sevenz_rust2::Error::PasswordRequired) => Ok(Opened::Locked {
                password_rejected: false,
            }),
            Err(_) if encrypted_headers && password.is_some() => Ok(Opened::Locked {
                password_rejected: true,
            }),
            Err(e) => Err(e).context("opening 7z metadata (incorrect password or damaged archive)"),
        };
    }
}

pub(super) async fn media<S: Source>(
    remote: &mut Remote<S>,
    file: usize,
    password: Option<&str>,
) -> Result<Media> {
    let size = remote.size(file).await?;
    let logical = Logical::new(remote, &[file]).await?;
    let archive = match open(remote, &logical, password).await? {
        Opened::Archive { archive, .. } => *archive,
        Opened::Locked {
            password_rejected: false,
        } => anyhow::bail!(
            "archive requires a password; use --password or the NZB password metadata"
        ),
        Opened::Locked {
            password_rejected: true,
        } => anyhow::bail!("opening 7z metadata (incorrect password or damaged archive)"),
    };
    let (entry_index, entry) = archive
        .files
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            e.has_stream && !e.is_directory && !e.is_anti_item && is_media_name(&e.name)
        })
        .max_by_key(|(_, e)| (!e.name.to_ascii_lowercase().contains("sample"), e.size))
        .context("7z archive does not contain a supported media file")?;
    let block_index = archive
        .stream_map
        .file_block_index
        .get(entry_index)
        .copied()
        .flatten()
        .context("7z media block is missing")?;
    let block = archive
        .blocks
        .get(block_index)
        .context("7z media block is invalid")?;
    // Copy and AES are independently seekable; compression and delta/BCJ
    // filters require prior decoded state and must not be mistaken for Copy.
    for coder in &block.coders {
        ensure!(
            matches!(coder.encoder_method_id(), [0] | [6, 0xf1, 7, 1]),
            "7z media is compressed or uses filters; partial MediaInfo extraction is unavailable"
        );
    }
    let aes: Vec<_> = block
        .coders
        .iter()
        .filter(|c| c.encoder_method_id() == [6, 0xf1, 7, 1])
        .collect();
    ensure!(aes.len() <= 1, "unsupported 7z encryption chain");
    let cipher = if let Some(coder) = aes.first() {
        Some(crypto::sevenz(coder.properties(), password).await?)
    } else {
        None
    };
    let streams = archive.stream_map.block_first_pack_stream_index();
    let stream = *streams
        .get(block_index)
        .context("7z packed stream is missing")?;
    let next_stream = streams
        .get(block_index + 1)
        .copied()
        .unwrap_or(archive.pack_sizes().len());
    ensure!(
        next_stream == stream + 1,
        "7z multi-input media stream cannot be inspected partially"
    );
    let offset = 32u64
        .checked_add(archive.pack_pos())
        .and_then(|p| p.checked_add(*archive.stream_map.pack_stream_offsets().get(stream)?))
        .context("7z packed offset overflow")?;
    let packed = *archive
        .pack_sizes()
        .get(stream)
        .context("7z packed size is missing")?;
    let unpacked = block.get_unpack_size();
    ensure!(
        packed >= unpacked && packed - unpacked < if cipher.is_some() { 16 } else { 1 },
        "invalid 7z stored stream size"
    );
    ensure!(
        offset <= size && packed <= size - offset,
        "7z packed stream exceeds archive size"
    );
    let first_file = *archive
        .stream_map
        .block_first_file_index
        .get(block_index)
        .context("7z block file index is missing")?;
    let plaintext_offset = archive
        .files
        .get(first_file..entry_index)
        .context("7z media file order is invalid")?
        .iter()
        .filter(|e| e.has_stream)
        .try_fold(0u64, |n, e| n.checked_add(e.size))
        .context("7z media offset overflow")?;
    ensure!(
        plaintext_offset <= unpacked && entry.size <= unpacked - plaintext_offset,
        "7z media exceeds decoded block size"
    );
    // AES ranges start at the beginning of the encrypted block; plain Copy
    // ranges can instead start directly at this entry's logical offset.
    let (offset, plaintext_offset) = if cipher.is_some() {
        (offset, plaintext_offset)
    } else {
        (offset + plaintext_offset, 0)
    };
    Ok(Media {
        name: entry.name.clone(),
        spans: vec![Span {
            file,
            offset,
            size: entry.size,
            crypto: cipher,
            plaintext_offset,
            cbc_previous: None,
        }],
        expected_size: None,
        volumes: vec![],
        password: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn encoded_header_limits_are_checked_before_decompression() {
        let mut header = vec![0x17, 6, 0, 1, 9, 10, 0, 7, 11, 1, 0, 1, 1, 0, 12, 0xff];
        header.extend((3 * 1024 * 1024u64).to_le_bytes());
        header.extend([0, 0]);
        assert!(validate_encoded_header(&header)
            .unwrap_err()
            .to_string()
            .contains("decoded metadata exceeds"));
    }
    #[test]
    fn uncached_ranges_never_appear_as_zero_filled_data() {
        let mut reader = HeaderReader {
            size: 100,
            position: 0,
            chunks: BTreeMap::from([(0, vec![1, 2, 3])]),
            missing: None,
        };
        let mut out = [0; 8];
        assert_eq!(reader.read(&mut out).unwrap(), 3);
        assert_eq!(&out[..3], &[1, 2, 3]);
        assert_eq!(
            reader.read(&mut out).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        assert_eq!(reader.missing, Some((3, 97)));
        assert_eq!(reader.seek(SeekFrom::End(-1)).unwrap(), 99);
        assert!(reader.seek(SeekFrom::End(1)).is_err());
    }
}
