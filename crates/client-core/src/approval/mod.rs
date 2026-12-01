//! A request says what it asks, typed, as its adapter read it, so no client reads an agent's tools.

#[cfg(test)]
mod tests;
mod tool_use;

pub use tool_use::{Given, ToolUseAnswer, ToolUseAsked};

mod answering;
pub use answering::{Answered, Approval, claims_of_the_asker};
