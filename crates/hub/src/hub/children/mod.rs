//! The other worktrees recorded for a workspace, which go when it's archived. Nothing makes them yet.

mod recorded;
mod removing;
#[cfg(test)]
mod tests;

pub(super) use removing::{archive_would_lose, would_lose};
