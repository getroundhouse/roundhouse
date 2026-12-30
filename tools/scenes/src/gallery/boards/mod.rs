//! Extra views of app scenes used in design comparisons. The app galleries choose their own frames.

mod accounts;
mod catalog;
mod common;
mod comparisons;
mod edits;
mod file_bar;
mod lists;
mod machines;
mod notices;
mod projects;
mod providers;
mod ranges;
mod updates;
mod writing;

pub(crate) use catalog::screens;
pub(crate) use comparisons::COMPARISON_SCREENS;
pub(crate) use ranges::RANGE_SCREENS;

use super::frame::Frame;
use super::steps::{Screen, Step};
use super::worlds;
