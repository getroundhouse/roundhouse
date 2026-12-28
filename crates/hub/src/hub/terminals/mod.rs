//! Each terminal's record is kept in memory, since its shell lasts only as long as its worker. A worker's list of what
//! it runs is all that makes and removes records, so they hold while the worker isn't connected.

#[cfg(test)]
mod tests;

mod calls;
mod copy;
mod open_terminals;
mod opening;
mod reading;
mod running;
mod screens;

pub(crate) use open_terminals::Terminals;
pub(crate) use screens::Watcher;
#[cfg(test)]
pub(crate) use tests::worker::TerminalWorker;
