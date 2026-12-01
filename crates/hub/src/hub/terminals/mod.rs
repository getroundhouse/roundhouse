//! Each terminal's record is kept in memory, since its shell lasts only as long as its worker.

#[cfg(test)]
mod tests;

mod copy;
mod open_terminals;
mod opening;
mod reading;
mod terminal_calls;
mod watching;

use open_terminals::{Open, Outcome, Stage};
pub(crate) use open_terminals::{Queued, Terminals};
pub(crate) use watching::Watcher;
