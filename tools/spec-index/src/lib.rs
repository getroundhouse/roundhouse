//! The spec, read as its areas, their parts, sections and rules, and the screens beside each rule. The spec's page
//! shows it, and writes it beside the page as JSON, so another viewer can be drawn from it too. A test names the rule
//! it holds by the rule's slug, which `spec-link` checks against it.

#![warn(clippy::wildcard_enum_match_arm)]

#[cfg(test)]
mod tests;

mod document;
mod folder;
mod found;
mod index;
mod link;
mod linking;
mod pictures;
mod screen_spec;
mod slug;

#[cfg(test)]
use folder::listed;

pub use document::area;
pub use folder::read;
pub(crate) use found::sources_with;
pub use found::{Found, LinkedTest, in_source, linked_tests, sources};
pub use index::{
    Area, Block, Confirmation, Index, NOT_BUILT, Place, Places, Screen, ScreenName, Section, Size, Table, UNCONFIRMED,
};
pub use link::Link;
pub use pictures::{FoundPicture, LinkedPicture, linked_pictures};
pub use screen_spec::{Named, ScreenSpec};
pub use slug::slug;
