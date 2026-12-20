//! A call's result arrives as a separate event, often with other calls in between, so it's found in the log by
//! [`super::around`].

use super::around::{Answer, Outcome, Reply, Subagent};

mod advisor;
pub(super) mod agent;
pub(crate) mod block;
mod browser;
mod change_asked;
pub(super) mod command;
mod files;
mod highlight;
mod image;
mod marks;
mod notebook;
mod numbered;
mod other;
mod output;
mod patch;
mod preview;
pub(super) mod proposal;
mod search;
mod to_subagents;
pub(super) mod typed;
mod web;

pub(crate) use change_asked::ChangeAsked;
pub use preview::{EditPreview, edit_preview};

use super::line;

mod calls;
pub(super) use calls::{Toggle, amount, call, result, shown, shown_result};
