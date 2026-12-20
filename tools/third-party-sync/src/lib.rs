//! Keeps each copy of another project's code in `third_party/<copy>/vendor` on the upstream release its pin in
//! [`Pin::ours`] names, with our changes kept as patches in `third_party/<copy>/patches`. `third_party/README.md` says
//! how a copy is changed and how a release is taken.

#![warn(clippy::wildcard_enum_match_arm)]

mod cli;
mod copy;
mod cut;
mod digest;
mod error;
mod files;
mod git;
mod link;
mod members;
mod merge;
mod notice;
mod patch;
mod patches;
mod pin;
mod reads;
mod record;
mod scratch;
mod sync;
mod targets;
mod upstream;
mod verify;
mod versions;

pub use cli::run;
pub use error::Error;
pub use files::CopyPath;
pub use git::Git;
pub use patch::{Patched, drop_patch, patch};
pub use patches::PatchName;
pub use pin::{Commit, Kept, Moves, Pin, Release};
pub use reads::Read;
pub use record::{Record, Settling, Tree};
pub use sync::{Synced, sync};
pub use verify::verify;
pub use versions::Versions;
