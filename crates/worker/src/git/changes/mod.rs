//! What a worktree changes against its base, as [`protocol::model::ChangeSummary`] says.

mod listing;
mod reading;
mod seen;
mod summaries;
#[cfg(test)]
mod tests;

pub(super) use listing::{tracked, untracked};
pub(crate) use reading::version_now;
pub(crate) use summaries::ChangeSummaries;
pub(super) use summaries::compare;
