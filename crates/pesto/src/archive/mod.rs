//! Archive header inspection (issues #229 and #230).
//!
//! Shared by pesto, which inspects archives on local disk before posting so
//! the `.nzb` can declare how they were packaged, and penne, which reads the
//! same headers over NNTP for MediaInfo and `penne archive-info`. Only
//! headers are parsed here; callers own I/O and (in penne) decryption.

mod probe;
mod rar;
mod sevenz;

pub use probe::{
    archive_sets, probe_volumes, sevenz_header_is_encrypted, volume_key, ArchiveInfo, ArchiveKind,
    SEVENZ_AES, SEVENZ_COPY,
};
pub use rar::{rar4, rar5, RarHeader, Reader};
pub use sevenz::validate_encoded_header;
