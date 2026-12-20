//! Prompts and compactions come from the hub's lists and from every event the log is given, since the log holds only
//! a window. Between them they miss none, since each list is asked for once the subscription has started.

#[cfg(test)]
use protocol::event::SessionEvent;
#[cfg(test)]
use protocol::model::{CompactionLine, PromptLine, Seq};

#[cfg(test)]
use super::{Position, SessionLog};

#[cfg(test)]
mod tests;

mod prompts;
pub(super) use prompts::Outline;
