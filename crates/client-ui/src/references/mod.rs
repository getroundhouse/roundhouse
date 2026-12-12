//! An issue or a pull request a chat names, drawn as a chip whose colour is where it stands on GitHub, with its card
//! while the pointer rests on it and its menu on a right click. What draws one tells the hub which it shows, and the
//! hub reads those again once what it has is a minute old, and sends what changes, which redraws whatever drew it.

mod book;
mod card;
mod chip;
mod kept;
#[cfg(test)]
mod tests;

pub use chip::{PullRequestChip, ReferenceChip, pull_request};
pub use kept::{References, Waiter};
