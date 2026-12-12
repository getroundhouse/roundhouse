//! Following pull requests for the agent, which the hub tells through the chat's queue: each problem once, as a
//! prompt, and its stopping. It answers at once, with no task, so an agent whose CLI takes none follows as well.

#[cfg(test)]
mod tests;

mod calls;
mod said;
pub(super) use calls::{FOLLOW, STOP, definitions, follow, stop};
