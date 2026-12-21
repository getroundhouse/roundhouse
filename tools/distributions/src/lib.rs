//! Release inputs shared by the publisher and the update compatibility check. Planning a build doesn't read the
//! host system, a bucket or a signing key.

#![warn(clippy::wildcard_enum_match_arm)]

mod contents;
mod plan;
mod target;
#[cfg(test)]
mod tests;
mod version;

pub use contents::{Contents, LIBRARY, NOTICES, ONNX_NOTICES, Program};
pub use plan::{Archive, Desktop, Download, DownloadFormat, Hub, Plan, Provider, Signing, Smoke, provider_archive};
pub use target::{System, Target};
pub use version::version;
