//! Browse the folded chat without moving its reading position.

#[cfg(test)]
use protocol::model::{CompactionLine, PromptLine};

mod feedback;
mod hover;
mod input;
pub use feedback::{OutlineClick, OutlineFeedback};
mod list;
mod milestones;
mod position;
mod rail;
mod steps;
#[cfg(test)]
mod tests;

mod ticks;
use milestones::{Kind, Line, PromptSender};
#[cfg(test)]
use steps::{Step, selecting_stops, step};
use ticks::Jumps;
pub(super) use ticks::Outline;
#[cfg(test)]
use ticks::{MOST_TICKS, Tick, being_read, look, shown};
