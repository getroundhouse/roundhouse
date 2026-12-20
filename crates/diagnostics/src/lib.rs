//! The chat's diagnostic history. The tool, desktop and copy action share this projection.
//! Keep the raw session event out of every consumer. Add a new observation in the catalog,
//! or project an existing event in `recorded` when the log already has one.

#![warn(clippy::wildcard_enum_match_arm)]

mod attributes;
mod catalog;
mod credentials;
mod evidence;
pub mod export;
#[cfg(test)]
mod export_tests;
mod fields;
mod recorded;
#[cfg(test)]
mod tests;

pub use attributes::{Attribute, Attributes, Group};
pub use catalog::{Category, Fact, Source};
pub use credentials::{Access, LoginHistory};
pub use evidence::{Comparison, Entry, Failure, History};
pub use fields::{
    Approval, Block, Command, CommandEnd, Compaction, Coverage, CoverageLevel, Launch, Resolution, Sender,
};
