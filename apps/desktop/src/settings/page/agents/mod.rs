//! The app never works out which login an agent will run under, since that's the hub's to decide.

use super::Asking;

mod account_list;
mod choosing;
mod kept;
mod panel;
mod reserving;
mod row;
mod signing_in;
#[cfg(test)]
mod tests;
pub(super) mod words;

pub(super) use account_list::page;
pub(super) use panel::command;
pub(super) use reserving::{CHOICES, says, week};
