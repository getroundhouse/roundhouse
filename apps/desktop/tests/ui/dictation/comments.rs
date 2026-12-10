use client_core::fake_hub::{WorkerReads, World};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Focusable as _, TestAppContext};
use protocol::model::{
    ChangeStatus, ChangeSummary, ChangedFile, ChangedFileAt, CommitId, FileContents, FileDiff, FileDiffBody, GitDiff,
    LineCounts, Observation, Observed, Rev, SessionStatus, WorkspaceId,
};

use super::support::{hear, hearing, hold_option_space, let_go, live, ready};
use crate::support::{Diff, FakeHub, Ui};

const BASE_COMMIT: &str = "3f4c19c8a2d1e0b7f6a5c4d3e2f1a0b9c8d7e6f5";

pub(super) const SIGNALS_PATCH: &str = "diff --git a/signals.txt b/signals.txt
new file mode 100644
index 0000000..814f4a4
--- /dev/null
+++ b/signals.txt
@@ -0,0 +1,2 @@
+one
+two
";

const A_TWO_LINES: &str = "diff --git a/a.txt b/a.txt
index 5626abf..814f4a4
--- a/a.txt
+++ b/a.txt
@@ -1 +1,2 @@
 one
+two
";

const A_THREE_LINES: &str = "diff --git a/a.txt b/a.txt
index 5626abf..925a5b5
--- a/a.txt
+++ b/a.txt
@@ -1 +1,3 @@
 one
+two
+three
";

pub(super) fn open_diff<'a>(
    cx: &'a mut TestAppContext,
    patch: &str,
    base: Option<(&str, &str)>,
) -> (FakeHub, Ui<'a>, Diff, WorkspaceId) {
    let mut world = World::default();
    world.accept_submissions = true;
    let repo = world.repo("signals");
    let workspace = world.workspace(&repo, "ledger");
    world.chat(&workspace, SessionStatus::Idle, Vec::new());
    world.diffs.insert(
        workspace.clone(),
        GitDiff { base_commit: CommitId::from(BASE_COMMIT), patch: patch.to_string(), truncated: false },
    );
    if let Some((path, text)) = base {
        world.base_files.insert(path.to_string(), FileContents::Text { text: text.to_string(), version: None });
    }
    let fake = FakeHub::holding(world);
    let mut ui = Ui::open_on(cx, &fake);
    ui.wait("the workspace", |ui| ui.view().selected() == Some(&workspace) && ui.pane().is_some());
    let diff = ui.open_changes();
    (fake, ui, diff, workspace)
}

#[gpui_kit::test]
fn a_comment_can_be_dictated_cancelled_and_saved_with_its_last_words(cx: &mut TestAppContext) {
    let (_fake, mut ui, diff, _) = open_diff(cx, SIGNALS_PATCH, None);
    let engine = ready(&mut ui);
    ui.open_diff_of(&diff, "signals.txt");
    ui.start_comment(&diff, "signals.txt", 2);
    ui.input("Please");
    hold_option_space(&mut ui);
    let audio = engine.saying("fix the test. / in hub");
    hear(&mut ui, &audio);
    hearing(&mut ui, "in");
    assert_eq!(engine.last_hints().words(), ["signals"], "the file it's on");
    assert!(!ui.has("save-comment") && !ui.has("cancel-comment"));

    ui.click(dictation_ui::CANCEL);
    let_go(&mut ui);
    assert_eq!(ui.cx.read_entity(&diff.file, |f, cx| f.writing(cx).unwrap().text), "Please");
    assert!(ui.has("save-comment"));
    hold_option_space(&mut ui);
    hear(&mut ui, &audio);
    hearing(&mut ui, "in");
    ui.press("enter");

    ui.wait("a comment with its final sentence", |ui| {
        ui.comments(&diff).iter().any(|c| c.text == "Please Fix the test. In hub.")
    });
    assert!(live(&mut ui).is_none());
}

/// The words being dictated show on a separate line in the box, and the recording controls in place of its
/// buttons, with nothing more typed in its field, and the box grows with them.
#[gpui_kit::test]
fn a_comment_s_box_grows_with_the_words_being_dictated_and_stays_above_the_line_below(cx: &mut TestAppContext) {
    let (_fake, mut ui, diff, _) = open_diff(cx, A_THREE_LINES, Some(("a.txt", "one\n")));
    let engine = ready(&mut ui);
    ui.open_diff_of(&diff, "a.txt");
    ui.start_comment(&diff, "a.txt", 2);
    ui.input("Could we keep the status visible?");
    let below = |ui: &mut Ui<'_>| ui.bounds("add-comment-new-3").top();
    let (field, band) = (ui.bounds("comment-draft"), ui.bounds("comment-draft-band"));
    assert!(band.bottom() <= below(&mut ui), "{band:?} with the words typed");

    hold_option_space(&mut ui);
    // Words not yet final, so nothing goes in the field.
    hear(&mut ui, &engine.saying("fix the flaky test in hub"));
    hearing(&mut ui, "fix");

    let (grown, band, line) = (ui.bounds("comment-draft"), ui.bounds("comment-draft-band"), below(&mut ui));
    assert!(grown.size.height > field.size.height, "with the words being dictated: {field:?} to {grown:?}");
    assert!(band.bottom() <= line, "{band:?} over the line below it at {line:?}");
}

#[gpui_kit::test]
fn hiding_the_diff_ends_its_recording_and_keeps_only_final_text(cx: &mut TestAppContext) {
    let (_fake, mut ui, diff, _) = open_diff(cx, A_TWO_LINES, Some(("a.txt", "one\n")));
    let engine = ready(&mut ui);
    ui.open_diff_of(&diff, "a.txt");
    ui.start_comment(&diff, "a.txt", 2);
    hold_option_space(&mut ui);
    let audio = engine.saying("fix the test. / in hub");
    hear(&mut ui, &audio);
    hearing(&mut ui, "in");

    ui.press("secondary-w");
    let_go(&mut ui);

    assert!(!ui.cx.read_entity(&diff.file, |f, cx| f.draft.as_ref().unwrap().dictation.read(cx).is_dictating()));
    assert_eq!(ui.cx.read_entity(&diff.file, |f, cx| f.writing(cx).unwrap().text), "Fix the test.");
    ui.open_diff_of(&diff, "a.txt");
    assert!(live(&mut ui).is_none());
    assert!(ui.has("save-comment"));
}

fn open_refreshable_diff(cx: &mut TestAppContext) -> (FakeHub, Ui<'_>, Diff, WorkspaceId, ChangedFile) {
    let mut world = World::default();
    world.accept_submissions = true;
    let repo = world.repo("signals");
    let workspace = world.workspace(&repo, "ledger");
    world.chat(&workspace, SessionStatus::Idle, Vec::new());
    world.base_files.insert("a.txt".to_string(), FileContents::Text { text: "one\n".to_string(), version: None });
    let patch_diff = FileDiff {
        base_commit: CommitId::from(BASE_COMMIT),
        version: None,
        body: FileDiffBody::Patch { patch: A_TWO_LINES.to_string(), next_line: None },
    };
    let a_file = ChangedFile {
        path: "a.txt".to_string(),
        from: None,
        status: ChangeStatus::Modified,
        lines: Some(LineCounts { added: 1, removed: 0 }),
        version: None,
        name_not_utf8: false,
    };
    let unchanged = FileDiff { base_commit: CommitId::from(BASE_COMMIT), version: None, body: FileDiffBody::Unchanged };
    let mut reads = WorkerReads::default();
    reads.file_diffs.insert(
        (ChangedFileAt { path: "a.txt".to_string(), untracked: false }, 0),
        vec![patch_diff.clone(), unchanged, patch_diff],
    );
    world.worker_reads.insert(workspace.clone(), reads);
    world.observations = vec![Observation::WorkspaceChanges {
        workspace_id: workspace.clone(),
        changes: Observed::Current { value: ChangeSummary::new(CommitId::from(BASE_COMMIT), vec![a_file.clone()]) },
        rev: Rev::new(1),
    }];
    let fake = FakeHub::holding(world);
    let mut ui = Ui::open_on(cx, &fake);
    ui.wait("the workspace", |ui| ui.view().selected() == Some(&workspace) && ui.pane().is_some());
    let diff = ui.open_changes();
    (fake, ui, diff, workspace, a_file)
}

#[gpui_kit::test]
fn a_refresh_that_removes_the_diff_ends_dictation_in_its_retained_comment(cx: &mut TestAppContext) {
    let (_fake, mut ui, diff, workspace, a_file) = open_refreshable_diff(cx);
    let engine = ready(&mut ui);
    ui.open_diff_of(&diff, "a.txt");
    ui.start_comment(&diff, "a.txt", 2);
    hold_option_space(&mut ui);
    let audio = engine.saying("fix the test. / in hub");
    hear(&mut ui, &audio);
    hearing(&mut ui, "in");

    let push_changes = |ui: &mut Ui<'_>, files: Vec<ChangedFile>, rev: u64| {
        let summary = ChangeSummary::new(CommitId::from(BASE_COMMIT), files);
        ui.view().feed().unwrap().take_observation(Observation::WorkspaceChanges {
            workspace_id: workspace.clone(),
            changes: Observed::Current { value: summary },
            rev: Rev::new(rev),
        });
    };
    push_changes(&mut ui, Vec::new(), 10);
    ui.wait("the comment to leave the refreshed diff", |ui| {
        ui.cx.read_entity(&diff.file, |f, cx| f.file(cx).is_none()) && !ui.has(dictation_ui::STOP)
    });

    assert!(!ui.cx.read_entity(&diff.file, |f, cx| f.draft.as_ref().unwrap().dictation.read(cx).is_dictating()));
    let_go(&mut ui);
    assert_eq!(ui.cx.read_entity(&diff.file, |f, cx| f.writing(cx).unwrap().text), "Fix the test.");
    push_changes(&mut ui, vec![a_file], 11);
    ui.wait("the retained comment to return", |ui| {
        ui.has("save-comment") && ui.cx.read_entity(&diff.file, |f, _| f.is_ready())
    });
    assert!(live(&mut ui).is_none());
    assert!(
        ui.cx.read_entity(&diff.file, |f, cx| f.draft.as_ref().unwrap().dictation.read(cx).can_dictate(cx)),
        "the returned comment is enabled"
    );
    let field = ui
        .cx
        .update_window(ui.handle, |_, window, _| window.within("comment-draft").find("input-state").bounds().center());
    ui.click_at(field.unwrap());
    assert!(
        ui.cx
            .update_window(ui.handle, |_, window, cx| {
                diff.file.read(cx).draft.as_ref().unwrap().input.focus_handle(cx).is_focused(window)
            })
            .unwrap()
    );
    hold_option_space(&mut ui);
    assert!(
        ui.cx.read_entity(&diff.file, |f, cx| f.draft.as_ref().unwrap().dictation.read(cx).is_dictating()),
        "the first press after the comment returns starts recording"
    );
    hear(&mut ui, &audio);
    hearing(&mut ui, "in");
    ui.press("alt-escape");
}
