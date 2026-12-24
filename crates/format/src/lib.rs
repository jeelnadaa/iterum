//! The backup format: encrypted, deduplicated, incremental, verifiable.
//!
//! This crate knows nothing about Windows, apps or the interface. It is small on
//! purpose, so the standalone recovery tool can open a backup with nothing else.
//! The bytes on disk are described in `docs/FORMAT.md`; the two must agree.

pub mod archive;
pub mod crypto;
mod error;
pub mod keys;
pub mod repo;
pub mod safe;
pub mod shares;
pub mod store;
pub mod tree;
pub mod vault;

pub use error::{Code, Error, Result};
pub use repo::{Repo, Snapshot};
pub use store::{LocalDir, Storage};

/// Newest format this build writes. Readers accept every version up to this one.
pub const VERSION: u16 = 1;
/// The product name is deliberately not part of the format.
pub const MAGIC: [u8; 4] = *b"PCBK";

/// Seconds since 1970, UTC.
pub fn now() -> i64 {
    time::OffsetDateTime::now_utc().unix_timestamp()
}
