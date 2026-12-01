//! A model's files on this device, and, with `download`, downloading them from Hugging Face and deleting them. Each
//! revision is kept in a folder of its own under `model_dir`, which holds that model alone.

#![warn(clippy::wildcard_enum_match_arm)]

#[cfg(feature = "download")]
mod download;
mod files;
#[cfg(test)]
mod tests;

#[cfg(feature = "download")]
pub use download::{DownloadError, FolderError, Progress, delete};
#[cfg(feature = "download")]
pub use fetching::{CheckError, FetchError, Fetched};
pub use files::{ModelFile, ModelFiles, bytes_on_disk};
