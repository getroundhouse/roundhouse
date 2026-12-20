//! Publishes a packaged release as an update, so that the only feed the release workflow signs is one it computed.
//!
//! The app trusts the update feed because the workflow signed it, so the workflow never signs what it reads from the
//! bucket. A run reads the published feed, uses it only once its signature matches the app's key, adds this release's
//! packages to it, and the workflow signs and uploads exactly that. Whoever can write to the bucket can then only
//! offer apps a feed the workflow signed, such as an older one, and can't get a feed of theirs signed.
//!
//! The feed and its signature are two uploads, so a run that stops between them leaves a pair that doesn't match.
//! Each run uploads the pair under `staging/` first, so whichever of the two matches its signature and is newer
//! becomes the base, and running again finishes the job.

mod bridge;
mod check;
pub(crate) mod feed;
mod floors;
mod merge;
mod prepare;
mod record;
mod run;
#[cfg(test)]
mod tests;
mod upload;

use bridge::bridge;
pub(crate) use check::check;
pub(crate) use feed::parse_version;
pub(crate) use floors::Floors;
#[cfg(test)]
use merge::merge;
pub(crate) use merge::metadata;
pub(crate) use prepare::prepare;
use record::record;
pub(crate) use run::Run;
pub(crate) use upload::upload;
