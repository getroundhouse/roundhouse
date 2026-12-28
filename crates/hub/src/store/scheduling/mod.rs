//! What `crate::scheduling` keeps: whether a chat may start work, its queue, and how far it has read its worker.

mod asking;
mod commit;
mod controlled;
mod diagnostics;
mod editing;
mod exiting;
mod hub_requests;
mod logged;
mod moving;
mod outcomes;
mod reporting;
mod rows;
mod said;
mod schedule;
#[cfg(any(test, feature = "testing"))]
mod seeding;
mod spoken;
mod started;
mod starting_over;
mod submitting;
mod summary;
#[cfg(any(test, feature = "testing"))]
mod testing;
#[cfg(test)]
pub(crate) mod tests;
mod turns;
mod unfinished;

pub(super) use commit::Commit;
pub(crate) use commit::Committed;
pub(super) use logged::ONLY_IF_TAKEN;
pub(crate) use moving::InTheWay;
pub(crate) use reporting::Report;
pub(super) use rows::{WAITING, chat_has_waiting_prompt, prompt_waits_in, read_session};
pub(crate) use schedule::Schedule;
#[cfg(any(test, feature = "testing"))]
pub use seeding::execution_of;
pub(crate) use started::{FromWorker, RunLaunch};
pub use submitting::Submitted;
pub(super) use submitting::{submit_in, submit_on};
