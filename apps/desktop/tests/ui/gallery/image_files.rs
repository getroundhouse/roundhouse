#![cfg(test)]

use protocol::model::{CommitId, GitDiff};
use test_hub::TestHub;

use super::worktree::{SHOT_HEIGHT, png};
use super::worlds::{finished_chat, sidebar};
use super::{patch, pictures};

pub(crate) const CHANGED: &str = "docs/spec/screens/sidebar.png";
const ADDED: &str = "docs/spec/screens/sidebar-narrow.png";

pub(super) fn changed_images() -> TestHub {
    let hub = TestHub::new();
    let focus = sidebar(&hub);
    finished_chat(&hub, &focus);
    let base_commit = CommitId::from(patch::BASE_COMMIT);
    hub.set_diff(&focus, GitDiff { base_commit, patch: patch::IMAGES.to_string(), truncated: false });
    hub.set_base_file(CHANGED, png(pictures::badge(SHOT_HEIGHT, true)));
    hub.set_worktree_file(CHANGED, png(pictures::badge(SHOT_HEIGHT, false)));
    hub.set_worktree_file(ADDED, png(pictures::badge(SHOT_HEIGHT, false)));
    hub
}
