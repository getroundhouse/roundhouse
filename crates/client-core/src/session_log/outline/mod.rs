//! The main chat watches prompt and compaction lines beyond its visible window.

#[cfg(test)]
mod tests;

mod prompts;
pub(super) use prompts::Outline;
