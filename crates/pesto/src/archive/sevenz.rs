//! 7z metadata safety checks shared by pesto and penne (issues #229/#230).
use std::io;

use anyhow::{ensure, Context, Result};
use sevenz_rust2::{Archive, Password};

// Read only the encoded-header stream description as a synthetic plain
// header. This lets us bound decoded metadata, dictionary allocation and KDF
// work before the library decompresses/decrypts the real metadata stream.
pub fn validate_encoded_header(header: &[u8]) -> Result<()> {
    if header.first() != Some(&0x17) {
        return Ok(());
    }
    let mut plain = vec![1, 4];
    plain.extend_from_slice(&header[1..]);
    plain.push(0);
    let mut archive_bytes = b"7z\xbc\xaf\x27\x1c\x00\x04".to_vec();
    archive_bytes.extend([0; 4]);
    archive_bytes.extend(0u64.to_le_bytes());
    archive_bytes.extend((plain.len() as u64).to_le_bytes());
    archive_bytes.extend(crate::yenc::crc32(&plain).to_le_bytes());
    let crc = crate::yenc::crc32(&archive_bytes[12..32]);
    archive_bytes[8..12].copy_from_slice(&crc.to_le_bytes());
    archive_bytes.extend(plain);
    let description = Archive::read(&mut io::Cursor::new(archive_bytes), &Password::empty())
        .context("invalid 7z encoded header description")?;
    ensure!(
        description.blocks.len() == 1,
        "unsupported 7z metadata stream layout"
    );
    ensure!(
        description
            .pack_sizes()
            .iter()
            .all(|s| *s <= 2 * 1024 * 1024),
        "7z packed metadata exceeds inspection limit"
    );
    for block in &description.blocks {
        ensure!(
            block.get_unpack_size() <= 2 * 1024 * 1024,
            "7z decoded metadata exceeds inspection limit"
        );
        for coder in &block.coders {
            let properties = coder.properties();
            match coder.encoder_method_id() {
                [6, 0xf1, 7, 1] => {
                    let power = properties
                        .first()
                        .context("missing 7z header encryption properties")?
                        & 0x3f;
                    ensure!(
                        power <= 20 || power == 0x3f,
                        "7z header password derivation exceeds inspection CPU limit"
                    );
                }
                [3, 1, 1] => {
                    ensure!(properties.len() >= 5, "truncated 7z header LZMA properties");
                    ensure!(
                        u32::from_le_bytes(properties[1..5].try_into()?) <= 64 * 1024 * 1024,
                        "7z metadata dictionary exceeds inspection memory limit"
                    );
                }
                [0x21] => {
                    ensure!(
                        properties.first().is_some_and(|p| *p <= 28),
                        "7z metadata dictionary exceeds inspection memory limit"
                    );
                }
                [0] => (),
                _ => anyhow::bail!("unsupported compressed 7z metadata method"),
            }
        }
    }
    Ok(())
}
