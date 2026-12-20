//! A model's files on this device, and, with `download`, downloading them from Hugging Face and deleting them. Each
//! revision has its own folder under `model_dir`, which holds only that model. On a Mac, whether its macOS is new
//! enough for a model.

#![warn(clippy::wildcard_enum_match_arm)]

#[cfg(feature = "download")]
mod download;
mod files;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(test)]
mod tests;

#[cfg(feature = "download")]
pub use download::{DownloadError, FolderError, Progress, delete};
#[cfg(feature = "download")]
pub use fetching::{CheckError, FetchError, Fetched};
pub use files::{ModelFile, ModelFiles, bytes_on_disk};
#[cfg(target_os = "macos")]
pub use macos::macos_is_at_least;
