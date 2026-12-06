//! Reading a diff again from the hub: the file the file tab shows, read by itself in pages, and what's open and the
//! place kept as a summary gives it another version.

#![cfg(test)]

use std::fmt::Write as _;

use client_core::fake_hub::{WorkerReads, World};
use desktop::file_diff::FileDiff;
use gpui_kit::{AppContext as _, ScrollDelta, TestAppContext, point, px};
use protocol::model::{
    ChangeStatus, ChangeSummary, ChangedFile, ChangedFileAt, CommitId, FileContents, FileDiff as ProtocolFileDiff,
    FileDiffBody, FileVersion, LineCounts, Observation, Observed, Rev, SessionStatus, WorkspaceId,
};
use spec_link::spec;

use crate::diff_lines::down_at_the_end;
use crate::support::{Diff, FakeHub, Ui};

pub(crate) const BASE: &str = "3f4c19c8a2d1e0b7f6a5c4d3e2f1a0b9c8d7e6f5";

fn summary_of(workspace: &WorkspaceId, path: &str, version: &str, rev: u64) -> Observation {
    let file = ChangedFile {
        path: path.into(),
        from: None,
        status: ChangeStatus::Modified,
        lines: Some(LineCounts { added: 2, removed: 1 }),
        version: Some(FileVersion::from(version.to_string())),
        name_not_utf8: false,
    };
    let summary = ChangeSummary::listing_at_most(CommitId::from(BASE), vec![file], 100);
    Observation::WorkspaceChanges {
        workspace_id: workspace.clone(),
        changes: Observed::Current { value: summary },
        rev: Rev::new(rev),
    }
}

pub(crate) fn reloading_file_on_a_fake_hub<'a>(
    cx: &'a mut TestAppContext,
    path: &str,
    base: String,
    diffs: Vec<(&str, String)>,
) -> (FakeHub, Ui<'a>, Diff, WorkspaceId) {
    let mut world = World::default();
    let repo = world.repo("signals");
    let workspace = world.workspace(&repo, "ledger");
    world.chat(&workspace, SessionStatus::Idle, Vec::new());
    world.base_files.insert(path.to_string(), FileContents::Text { text: base });
    let mut reads = WorkerReads::default();
    let pages = diffs
        .into_iter()
        .map(|(version, patch)| ProtocolFileDiff {
            base_commit: CommitId::from(BASE),
            version: Some(FileVersion::from(version.to_string())),
            body: FileDiffBody::Patch { patch, next_line: None },
        })
        .collect();
    reads.file_diffs.insert((ChangedFileAt { untracked: false, path: path.to_string() }, 0), pages);
    world.worker_reads.insert(workspace.clone(), reads);
    world.observations = vec![summary_of(&workspace, path, "v1", 1)];
    let fake = FakeHub::holding(world);
    let mut ui = Ui::open_on(cx, &fake);
    ui.wait("a workspace", |ui| ui.view().selected().is_some() && ui.pane().is_some());
    let diff = ui.open_changes();
    ui.open_diff_of(&diff, path);
    (fake, ui, diff, workspace)
}

/// A file over the 4 MB of text the hub sends at once is too big to read whole, so its lines are read as they open.
#[gpui_kit::test]
#[spec(
    "diff/file-tab.md",
    "what-you-ve-opened-of-a-file-stays-open-when-its-diff-updates-such-as-at-the-end-of-a-turn-and-while-another-file-shows"
)]
#[spec(
    "diff/file-tab.md",
    "a-file-s-folds-open-however-big-the-file-is-unless-the-file-as-it-was-at-the-base-can-t-be-read"
)]
fn the_lines_of_a_file_too_big_to_read_whole_are_read_as_they_open(cx: &mut TestAppContext) {
    let lines = (1..=200_000).fold(String::new(), |mut text, n| {
        let _ = writeln!(text, "line {n:>20}");
        text
    });
    let line = |n: u32| format!("line {n:>20}");
    let head = "diff --git a/big.txt b/big.txt\nindex 1111111..2222222 100644\n--- a/big.txt\n+++ b/big.txt\n";
    let hunk_mid = format!(
        "@@ -99997,7 +99997,8 @@\n {}\n {}\n {}\n-{}\n+line one hundred thousand\n+and one\n {}\n {}\n {}\n",
        line(99_997),
        line(99_998),
        line(99_999),
        line(100_000),
        line(100_001),
        line(100_002),
        line(100_003),
    );
    let hunk_top =
        format!("@@ -1,5 +1,5 @@\n {}\n-{}\n+line two\n {}\n {}\n {}\n", line(1), line(2), line(3), line(4), line(5));
    let first_hunk = format!("{head}{hunk_mid}");
    let two_hunks = format!("{head}{hunk_top}{hunk_mid}");
    let (_fake, mut ui, diff, workspace) =
        reloading_file_on_a_fake_hub(cx, "big.txt", lines, vec![("v1", first_hunk), ("v2", two_hunks)]);
    let (below, further) = (("fold-down", 100_004_usize), ("fold-down", 100_024_usize));
    ui.wait("how many lines it has", |ui| ui.cx.read_entity(&diff.file, |f, _| f.has_read_the_base()));
    assert!(ui.has(below) && ui.has(("fold-up", 1_usize)), "folds that open, above the change and to the end");

    ui.click(below);

    let last = format!("line {:>20}", 100_023);
    ui.wait("the twenty lines below the change", |ui| {
        ui.cx.read_entity(&diff.file, |f, _| f.shows_line(100_024)).is_some_and(|line| line == last)
    });
    assert!(ui.has(further) && !ui.has(below), "the fold starts after them");

    // A change near the top makes the sides again, which keep what was read.
    ui.view().feed().unwrap().take_observation(summary_of(&workspace, "big.txt", "v2", 2));
    ui.wait("the sides made again with the change near the top", |ui| {
        ui.cx.read_entity(&diff.file, |f, cx| f.is_ready() && f.file(cx).is_some_and(|f| f.hunks().len() == 2))
    });
    let shown = ui.cx.read_entity(&diff.file, |f, _| f.shows_line(100_024));
    assert_eq!(shown.as_deref(), Some(&*last), "the lines read still show, without being read again");
}

/// `long.txt` changed at line 30, as `v1`, and with a line added at line 2 too, as `v2`, which moves the lines below.
const ONE_HUNK: &str = "diff --git a/long.txt b/long.txt\nindex 1f2e3d4..5c6b7a8 100644\n--- a/long.txt\n+++ b/long.txt\n\
    @@ -27,7 +27,7 @@\n line 27\n line 28\n line 29\n-line 30\n+line thirty\n line 31\n line 32\n line 33\n";
const TWO_HUNKS: &str = "diff --git a/long.txt b/long.txt\nindex 1f2e3d4..9999999 100644\n--- a/long.txt\n+++ b/long.txt\n\
    @@ -1,5 +1,6 @@\n line 1\n-line 2\n+line two\n+line two and a half\n line 3\n line 4\n line 5\n\
    @@ -27,7 +28,7 @@\n line 27\n line 28\n line 29\n-line 30\n+line thirty\n line 31\n line 32\n line 33\n";

/// `long.txt` of `lines` lines, its diff `v1` until a summary gives it `v2`.
fn a_long_file_read_again(cx: &mut TestAppContext, lines: u32) -> (FakeHub, Ui<'_>, Diff, WorkspaceId) {
    let text = (1..=lines).map(|n| format!("line {n}\n")).collect::<Vec<_>>().concat();
    let diffs = vec![("v1", ONE_HUNK.to_string()), ("v2", TWO_HUNKS.to_string())];
    reloading_file_on_a_fake_hub(cx, "long.txt", text, diffs)
}

fn read_again(ui: &mut Ui<'_>, diff: &Diff, workspace: &WorkspaceId) {
    ui.view().feed().unwrap().take_observation(summary_of(workspace, "long.txt", "v2", 2));
    ui.wait("the change near the top", |ui| {
        ui.cx.read_entity(&diff.file, |f, cx| f.file(cx).is_some_and(|f| f.hunks().len() == 2))
    });
}

#[gpui_kit::test]
#[spec(
    "diff/file-tab.md",
    "what-you-ve-opened-of-a-file-stays-open-when-its-diff-updates-such-as-at-the-end-of-a-turn-and-while-another-file-shows"
)]
fn what_was_opened_stays_open_when_the_diff_loads_again(cx: &mut TestAppContext) {
    let (_fake, mut ui, diff, workspace) = a_long_file_read_again(cx, 40);
    ui.click(down_at_the_end());

    read_again(&mut ui, &diff, &workspace);

    assert!(!ui.has(down_at_the_end()), "the lines opened below the change are still open");
}

#[gpui_kit::test]
#[spec(
    "diff/file-tab.md",
    "what-you-ve-opened-of-a-file-stays-open-when-its-diff-updates-such-as-at-the-end-of-a-turn-and-while-another-file-shows",
    unconfirmed
)]
fn the_line_at_the_top_stays_where_it_is_as_the_diff_is_read_again_with_a_change_above_it(cx: &mut TestAppContext) {
    let (_fake, mut ui, diff, workspace) = a_long_file_read_again(cx, 200);
    ui.cx.update_entity(&diff.file, |f, cx| f.open_folded(34..201, cx));
    let top = |ui: &mut Ui<'_>| {
        ui.frame();
        ui.cx.read_entity(&diff.file, FileDiff::line_at_the_top)
    };
    ui.scroll("diff-lines", ScrollDelta::Pixels(point(px(0.), px(-1000.))));
    let before = top(&mut ui);
    assert!(before.as_deref().is_some_and(|line| line != "line 27"), "{before:?}");

    read_again(&mut ui, &diff, &workspace);

    assert_eq!(top(&mut ui), before);
}
