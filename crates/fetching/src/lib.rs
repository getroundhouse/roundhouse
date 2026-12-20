//! Fetching files over HTTP(S) on the caller's thread. It knows nothing of what it fetches, and has no async runtime,
//! so any client on any device can fetch with it.

#![warn(clippy::wildcard_enum_match_arm)]

mod checked;
mod fetcher;
mod lock;
#[cfg(any(test, feature = "testing"))]
pub mod serving;
mod unverified;

pub use checked::{CheckError, Expected, Fetched};
pub use fetcher::{FetchError, Fetcher};
pub use lock::FolderLock;
