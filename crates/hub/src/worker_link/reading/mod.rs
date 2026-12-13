//! What its agents say goes to their sessions, or is held until the hub says which agent each session has.

#[cfg(test)]
use std::collections::HashMap;

#[cfg(test)]
use protocol::model::RunId;
#[cfg(test)]
use protocol::worker::WorkerFrame;

#[cfg(test)]
mod tests;

mod frames;

pub(super) use frames::{newest_runs, read_frames, route, unreadable_reply};
