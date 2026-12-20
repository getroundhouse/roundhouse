//! A tick at the right of the chat for each prompt shows how far a long chat goes and where you are in it. The ticks
//! themselves aren't clicked, so they can stay small.

#[cfg(test)]
use protocol::model::{CompactionLine, PromptLine};

mod hover;
mod list;
mod steps;
#[cfg(test)]
mod tests;

mod ticks;
#[cfg(test)]
use steps::{Step, selecting_stops, step};
pub(super) use ticks::Outline;
use ticks::{Jumps, Kind, Line};
#[cfg(test)]
use ticks::{MOST_TICKS, Tick, being_read, look, shown};
