//! A signed manifest describes one build. The publisher adds its packages to the last verified feed and
//! signs that projection separately. Only the signing job can introduce a new package into either document.
//!
//! The workflow serializes publication per target. A retry after the manifest was written needs no packaging
//! or notarization. Once a signed feed reaches staging, a retry can also finish publication without signing.

mod candidate;
mod channel;
mod check;
pub(crate) mod feed;
mod floors;
mod hold;
mod manifest;
mod merge;
mod prepare;
pub(crate) mod promote;
mod record;
mod rehearsal;
mod run;
mod sample;
#[cfg(test)]
mod tests;
mod upload;

pub(crate) use channel::accepts;
pub(crate) use check::check;
pub(crate) use feed::parse_version;
pub(crate) use floors::Floors;
#[cfg(test)]
use merge::merge;
pub(crate) use merge::metadata;
pub(crate) use prepare::prepare;
use record::record;
pub(crate) use rehearsal::rehearse;
pub(crate) use run::Run;
pub(crate) use upload::upload;
