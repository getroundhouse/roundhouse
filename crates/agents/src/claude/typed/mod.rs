//! The hub has a frozen copy of this for what was recorded before the adapter typed its calls, and this one follows
//! the CLI, so they aren't one table.

mod calls;
mod outputs;
#[cfg(test)]
mod tests;

pub(super) use calls::{PLAN, QUESTIONS, call, kind};
pub(super) use outputs::say;
