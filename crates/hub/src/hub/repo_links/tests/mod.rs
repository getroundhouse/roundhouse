//! Linking a project to its repository on GitHub, against a stand-in for GitHub, and what the link gives the rest of
//! the hub, and what other tests link a repository with.

mod linking;
mod support;
pub(crate) use support::{linked_on_github, read_and_linked};
