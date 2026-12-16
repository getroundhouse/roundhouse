//! A debugging view, not the product's transcript.

mod approval;

#[cfg(test)]
mod tests;

mod printer;
mod prompts;
mod questions;
mod turns;

pub(crate) use printer::Printer;
use printer::about;
#[cfg(test)]
use printer::{called, came_back, denial, started};
#[cfg(test)]
use prompts::prompted;
#[cfg(test)]
use turns::{own_turn, request_failed};
