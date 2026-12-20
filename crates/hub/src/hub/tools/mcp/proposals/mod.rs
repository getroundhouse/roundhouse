#[cfg(test)]
mod tests;

mod answering;
mod calls;
pub(super) use answering::{ANSWER, answer};
mod described;
mod input;
mod media;
mod output;
pub(super) use calls::{GET, PROPOSE, REVISE, WITHDRAW, definitions, get, propose, revise, withdraw};
#[cfg(test)]
use described::describe;
pub(super) use described::pending;
#[cfg(test)]
use input::proposed;
pub(super) use output::pending_schema;
