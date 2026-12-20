//! Chips for Roundhouse and GitHub links. Each view reports what it draws in sight. The client shares subscriptions
//! across those views for proposals, issues and pull requests. Workspace and chat chips use records it already has.

mod book;
mod card;
mod chip;
mod kept;
pub mod prompt_links;
mod roundhouse;
#[cfg(test)]
mod tests;

pub use chip::{PullRequestChip, ReferenceChip, pull_request};
pub use kept::{Links, References, Waiter};
