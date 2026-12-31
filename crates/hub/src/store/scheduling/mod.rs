//! What `crate::scheduling` keeps: whether a chat may start work, its queue, and how far it has read its worker.

pub(super) mod activity;
pub(crate) use activity::{Activity, Phase};
mod asking;
pub(crate) use asking::Closing;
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
#[cfg(any(test, feature = "testing"))]
pub use seeding::ChatSeed;
mod spoken;
mod started;
mod starting_over;
mod submitting;
#[cfg(test)]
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
pub(super) use rows::{WAITING, prompt_waits_in, read_schedule, schedule_with_queue};
pub(crate) use schedule::Schedule;
pub(super) use schedule::end_of_log;
pub(crate) use started::{FromWorker, RunLaunch};
pub(crate) use submitting::MessageDelivery;
pub use submitting::Submitted;
pub(super) use submitting::{submit_in, submit_on};
pub(super) use unfinished::unfinished;
