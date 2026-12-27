//! The computers a person has connected, and running commands on them. A person allows each command, or commands for
//! the chat. These tools can neither allow anything nor say what's allowed.

mod calls;
mod schemas;

pub(super) use calls::{list, run, stop, watch};
pub(super) use schemas::{LIST, RUN, STOP, WATCH, definitions};
