//! Release inputs shared by the publisher and the update compatibility check. Planning a build doesn't read the
//! host system, a bucket or a signing key.

#![warn(clippy::wildcard_enum_match_arm)]

mod contents;
mod plan;
mod target;
#[cfg(test)]
mod tests;
mod version;

pub use contents::{Contents, LAUNCHER, LIBRARY, NOTICES, ONNX_NOTICES, Program};
pub use plan::{Archive, Desktop, Download, DownloadFormat, Hub, Plan, Provider, Signing, Smoke, provider_archive};
pub use target::{System, Target};
pub use version::{release_commit, version};

/// The last generation on the original host runs protocol 6. All five signed feeds retain 0.1.870,
/// whose hub ran protocols 3 and 4. Older installations cross that step before reaching this host.
pub const BRIDGE_WORKER: u64 = 6;

/// Only this database floor is satisfied by the original host. Every later floor needs a retained
/// release in the new channel. The original step must still predate the oldest supported workers.
pub fn covered_by_bridge(floor: &str, oldest: u64) -> bool {
    floor == "0.1.870" && oldest > 4
}
