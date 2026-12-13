//! Starting a workspace in the agent's project, with a chat whose agent gets the prompt it writes, which the asking
//! chat follows through its queue until that agent has it. It answers once the hub has recorded the start.

#[cfg(test)]
mod tests;

mod calls;
mod said;
pub(super) use calls::{START, definition, start};
