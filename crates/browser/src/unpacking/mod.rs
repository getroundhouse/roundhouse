//! Unpacking a zip archive of Chrome into a new folder, with its links and executable bits, which a Mac's `.app` needs
//! to start, and nothing outside the folder.

mod archive;
mod system;
#[cfg(test)]
mod tests;

pub use archive::UnpackError;
pub(crate) use archive::unpack;
