//! Linking a project to its repository on GitHub, and adding one by its link alone, against a stand-in for GitHub,
//! and what the link gives the rest of the hub, and what other tests link a repository with.

mod adding;
mod linking;
mod listing;

mod support;
use support::{holding, hub_reading, named, repo, url};
pub(crate) use support::{linked_on_github, read_and_linked};
