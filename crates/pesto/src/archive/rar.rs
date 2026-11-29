//! RAR4/RAR5 block header parsing (issues #229/#230).
//!
//! Shared by pesto (inspecting archives on local disk before posting) and
//! penne (MediaInfo and `archive-info` over NNTP). Pure functions over one
//! header's bytes: callers own I/O, decryption and walking the volume.
use anyhow::{bail, ensure, Result};

/// One RAR4/RAR5 block header, as far as archive inspection needs it.
#[derive(Debug, Clone, Default)]
pub struct RarHeader {
    pub packed: u64,
    pub unpacked: Option<u64>,
    pub name: Option<String>,
    pub stored: bool,
    pub encrypted: bool,
    pub encryption_record: Option<Vec<u8>>,
    pub salt: Option<[u8; 8]>,
    pub before: bool,
    pub after: bool,
    pub end: bool,
    /// Main archive header with the solid flag (RAR4 0x0008, RAR5 0x0004).
    pub solid: bool,
}

// RAR4 field layout and flags: UnRAR headers.hpp / arcread.cpp.
// https://github.com/pmachapman/unrar/blob/master/arcread.cpp
pub fn rar4(bytes: &[u8]) -> Result<RarHeader> {
    let mut r = Reader::new(bytes);
    r.take(2)?;
    let kind = r.byte()?;
    let flags = r.u16()?;
    let length = r.u16()? as usize;
    ensure!(
        length >= 7 && length <= bytes.len(),
        "invalid RAR4 header size"
    );
    let packed_low = if flags & 0x8000 != 0 {
        r.u32()? as u64
    } else {
        0
    };
    let mut h = RarHeader {
        packed: packed_low,
        unpacked: None,
        name: None,
        stored: false,
        encrypted: kind == 0x73 && flags & 0x80 != 0,
        encryption_record: None,
        salt: None,
        before: flags & 1 != 0,
        after: flags & 2 != 0,
        end: kind == 0x7b,
        solid: kind == 0x73 && flags & 0x08 != 0,
    };
    if kind == 0x74 {
        ensure!(flags & 0x8000 != 0, "RAR4 file header lacks packed size");
        let mut unpacked = r.u32()? as u64; // Unpacked size.
        r.take(1 + 4 + 4)?; // OS, CRC, time.
        let version = r.byte()?;
        ensure!(
            flags & 4 == 0 || version >= 29,
            "legacy pre-AES RAR encryption is unsupported"
        );
        h.stored = r.byte()? == 0x30;
        let name_length = r.u16()? as usize;
        r.u32()?; // Attributes.
        if flags & 0x100 != 0 {
            h.packed |= (r.u32()? as u64) << 32;
            unpacked |= (r.u32()? as u64) << 32;
        }
        h.unpacked = Some(unpacked);
        let name = r.take(name_length)?;
        ensure!(r.position <= length, "RAR4 name exceeds header");
        h.name = Some(
            String::from_utf8_lossy(name.split(|b| *b == 0).next().unwrap_or_default())
                .into_owned(),
        );
        h.encrypted = flags & 4 != 0;
        if flags & 0x400 != 0 {
            h.salt = Some(r.take(8)?.try_into()?);
        }
        // Directory records cannot be treated as file data.
        if flags & 0xe0 == 0xe0 {
            h.name = None;
        }
    }
    Ok(h)
}

// https://www.rarlab.com/technote.htm : General archive block format,
// File header / Compression information, and File encryption extra record.
pub fn rar5(bytes: &[u8]) -> Result<RarHeader> {
    let mut r = Reader::new(bytes);
    r.take(4)?;
    let body_length = usize::try_from(r.vint()?)?;
    let length = r
        .position
        .checked_add(body_length)
        .ok_or_else(|| anyhow::anyhow!("RAR5 header overflow"))?;
    ensure!(length <= bytes.len(), "truncated RAR5 header");
    let kind = r.vint()?;
    let flags = r.vint()?;
    let extra = if flags & 1 != 0 {
        usize::try_from(r.vint()?)?
    } else {
        0
    };
    let packed = if flags & 2 != 0 { r.vint()? } else { 0 };
    let mut h = RarHeader {
        packed,
        unpacked: None,
        name: None,
        stored: false,
        encrypted: kind == 4,
        encryption_record: None,
        salt: None,
        before: flags & 8 != 0,
        after: flags & 16 != 0,
        end: kind == 5,
        solid: false,
    };
    if kind == 2 {
        let file_flags = r.vint()?;
        let unpacked = r.vint()?; // Unpacked size.
        h.unpacked = (file_flags & 8 == 0).then_some(unpacked);
        r.vint()?; // Attributes.
        if file_flags & 2 != 0 {
            r.take(4)?;
        }
        if file_flags & 4 != 0 {
            r.take(4)?;
        }
        h.stored = r.vint()? & 0x380 == 0;
        r.vint()?; // Host OS.
        let name_length = usize::try_from(r.vint()?)?;
        h.name = Some(String::from_utf8_lossy(r.take(name_length)?).into_owned());
        if file_flags & 1 != 0 {
            h.name = None;
        }
        ensure!(
            extra <= length && r.position <= length - extra,
            "invalid RAR5 extra area"
        );
        let mut extra_reader = Reader::new(&bytes[length - extra..length]);
        while extra_reader.position < extra {
            let size = usize::try_from(extra_reader.vint()?)?;
            let record = extra_reader.take(size)?;
            let mut record_reader = Reader::new(record);
            let kind = record_reader.vint()?;
            h.encrypted |= kind == 1;
            if kind == 1 {
                h.encryption_record = Some(record[record_reader.position..].to_vec());
            }
            ensure!(kind != 5, "RAR redirection entries are not media files");
        }
    }
    if kind == 1 {
        // Main archive header: archive flags, 0x0004 = solid.
        h.solid = r.vint()? & 0x0004 != 0;
    }
    if kind == 4 {
        h.encryption_record = Some(bytes[r.position..length].to_vec());
    }
    ensure!(r.position <= length, "RAR5 fields exceed header");
    Ok(h)
}

/// Bounds-checked little-endian reader over one header's bytes.
pub struct Reader<'a> {
    bytes: &'a [u8],
    pub position: usize,
}
impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }
    pub fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self
            .position
            .checked_add(n)
            .ok_or_else(|| anyhow::anyhow!("header overflow"))?;
        let result = self
            .bytes
            .get(self.position..end)
            .ok_or_else(|| anyhow::anyhow!("truncated archive header"))?;
        self.position = end;
        Ok(result)
    }
    pub fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    pub fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into()?))
    }
    pub fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }
    pub fn vint(&mut self) -> Result<u64> {
        let mut value = 0;
        for shift in (0..=63).step_by(7) {
            let byte = self.byte()?;
            ensure!(shift != 63 || byte <= 1, "RAR vint overflow");
            value |= ((byte & 0x7f) as u64) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        bail!("RAR vint overflow")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_truncated_and_overflowing_headers() {
        assert!(rar4(&[0; 6]).is_err());
        assert!(rar5(&[0; 5]).is_err());
        assert!(Reader::new(&[0xff; 10]).vint().is_err());
    }
    #[test]
    fn rar5_compression_and_encryption_flags() {
        // CRC, size, type=file, flags=data, packed size, file flags,
        // unpacked size, attrs, compression=stored, OS, name length, name.
        let bytes = [0, 0, 0, 0, 12, 2, 2, 4, 0, 4, 0, 0, 0, 3, b'a', b'.', b'm'];
        let h = rar5(&bytes).unwrap();
        assert!(h.stored);
        let mut compressed = bytes;
        compressed[11] = 0x80;
        assert!(rar5(&compressed).is_err()); // Truncated two-byte vint.
        assert!(rar5(&[0, 0, 0, 0, 2, 4, 0]).unwrap().encrypted);
    }
}
