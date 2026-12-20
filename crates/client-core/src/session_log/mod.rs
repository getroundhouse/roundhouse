//! A window of one session's events, never all of them. Rows are indexed by each event's [`Position`], so an index
//! means the same thing however much is loaded.

#[cfg(test)]
use std::ops::Range;

#[cfg(test)]
use protocol::event::{EventBody, SessionEvent};
#[cfg(test)]
use protocol::model::{QueuedPrompt, Seq};
#[cfg(test)]
use protocol::tail::StreamDelta;

mod approvals;
mod outline;
mod pages;
mod position;
mod prompts;
// Goes at client protocol 7 once each reconnect replaces the recent transcript and discards old pages.
mod restart;

pub use approvals::RecordedApprovals;
use pages::before_live;
pub use position::Position;
pub use prompts::{PromptAt, PromptState, Settled};

#[cfg(test)]
mod laws;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod switching;

#[cfg(test)]
mod retention;

mod log;
pub use log::{Changes, MAX_LOADED_EVENTS, Row, SessionLog};
