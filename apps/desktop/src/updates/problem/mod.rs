#[cfg(test)]
use std::time::{Duration, SystemTime};

#[cfg(test)]
use super::answer::Answer;

#[cfg(test)]
mod tests;

mod failure;

pub(crate) use failure::Said;
pub use failure::{Kind, Problem, Refusal, Step};
pub(super) use failure::{OutOfReach, Shown, problem};
