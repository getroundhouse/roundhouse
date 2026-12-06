#![cfg(test)]

use protocol::model::{CommitId, FileContents, GitDiff, WorktreeFiles};

use super::patch;
use super::worlds::{finished_chat, sidebar};
use client_core::fake_hub::World;

pub(crate) const DRAWING: &str = "flow.svg";

/// A flow of three steps, whose middle one the branch colours another way, and whose last it marks.
const BEFORE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="360" height="160" viewBox="0 0 360 160">
  <rect x="20" y="50" width="80" height="60" rx="8" fill="#3b82f6"/>
  <path d="M100 80 H140" stroke="#94a3b8" stroke-width="4"/>
  <rect x="140" y="50" width="80" height="60" rx="8" fill="#22c55e"/>
  <path d="M220 80 H260" stroke="#94a3b8" stroke-width="4"/>
  <circle cx="290" cy="80" r="30" fill="#f59e0b"/>
</svg>
"##;

const AFTER: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="360" height="160" viewBox="0 0 360 160">
  <rect x="20" y="50" width="80" height="60" rx="8" fill="#3b82f6"/>
  <path d="M100 80 H140" stroke="#94a3b8" stroke-width="4"/>
  <rect x="140" y="50" width="80" height="60" rx="8" fill="#a855f7"/>
  <path d="M220 80 H260" stroke="#94a3b8" stroke-width="4"/>
  <circle cx="290" cy="80" r="30" fill="#f59e0b"/>
  <circle cx="290" cy="80" r="12" fill="#ffffff"/>
</svg>
"##;

/// As git writes it, from [`BEFORE`] to [`AFTER`].
fn changed() -> String {
    let (before, after): (Vec<&str>, Vec<&str>) = (BEFORE.lines().collect(), AFTER.lines().collect());
    let context = |line: &str| format!(" {line}\n");
    [
        format!("diff --git a/{DRAWING} b/{DRAWING}\nindex 1c2d3e4..5f6a7b8 100644\n"),
        format!("--- a/{DRAWING}\n+++ b/{DRAWING}\n@@ -1,7 +1,8 @@\n"),
        before[..3].iter().map(|line| context(line)).collect(),
        format!("-{}\n+{}\n", before[3], after[3]),
        before[4..6].iter().map(|line| context(line)).collect(),
        format!("+{}\n", after[6]),
        context(after[7]),
    ]
    .concat()
}

/// The workspace's branch changes [`DRAWING`], which All files lists too.
pub(super) fn changed_drawing() -> World {
    let mut world = World::default();
    let focus = sidebar(&mut world);
    finished_chat(&mut world, &focus);
    let base_commit = CommitId::from(patch::BASE_COMMIT);
    world.diffs.insert(focus, GitDiff { base_commit, patch: changed(), truncated: false });
    world.worktree = WorktreeFiles { paths: vec![DRAWING.to_string()], folders: Vec::new(), truncated: false };
    world.base_files.insert(DRAWING.to_string(), FileContents::Text { text: BEFORE.to_string(), version: None });
    world.worktree_files.insert(DRAWING.to_string(), FileContents::Text { text: AFTER.to_string(), version: None });
    world
}
