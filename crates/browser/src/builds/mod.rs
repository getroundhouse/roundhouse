//! The builds of Chrome for Testing in the hub's data directory, and following Google's Stable channel.
//!
//! In the folder `Builds` is given, each build is unpacked whole into a folder named for its version, such as
//! `158.0.8127.107/`, beside `<version>.wont-start` for one that didn't start where the build before it did. A
//! download is `<version>.zip` until it's unpacked into `<version>.unpacking/`, which is renamed into place once whole.

mod folder;
#[cfg(test)]
mod tests;
mod updating;

pub(crate) use folder::KEPT;
pub use folder::{Build, Builds, Source};
pub use updating::{UpdateError, Updated};
