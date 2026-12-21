use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Focusable as _, TestAppContext};
use protocol::model::{
    ChangeStatus, ChangeSummary, ChangedFile, ChangedFileAt, CommitId, FileContents, FileDiff, FileDiffBody, GitDiff,
    LineCounts, Observation, Observed, Rev, WorkspaceId,
};
use test_hub::{TestHub, WorkerReads};

use super::support::{hear, hearing, hold_option_space, let_go, live, ready};
use crate::support::{BASE_COMMIT, Diff, Ui, open_on_changes};

pub(super) const SIGNALS_PATCH: &str = "diff --git a/signals.txt b/signals.txt
new file mode 100644
index 0000000..814f4a4
--- /dev/null
+++ b/signals.txt
@@ -0,0 +1,2 @@
+one
+two
";

const A_PATCH: &str = "diff --git a/a.txt b/a.txt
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
) -> (TestHub, Ui<'a>, Diff, WorkspaceId) {
    open_on_changes(cx, |hub, workspace| {
        hub.set_diff(
            workspace,
            GitDiff { base_commit: CommitId::from(BASE_COMMIT), patch: patch.to_string(), truncated: false },
        );
        if let Some((path, text)) = base {
            hub.set_base_file(path, FileContents::Text { text: text.to_string(), version: None });
        }
    })
}

fn changes_of(workspace: &WorkspaceId, files: Vec<ChangedFile>) -> Observation {
    Observation::WorkspaceChanges {
        workspace_id: workspace.clone(),
        changes: Observed::Current { value: ChangeSummary::new(CommitId::from(BASE_COMMIT), files) },
        rev: Rev::default(),
    }
}

#[gpui_kit::test]
fn a_link_in_a_diff_comment_edits_as_one_and_saves_as_an_address(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff, workspace) = open_diff(cx, SIGNALS_PATCH, None);
    ui.open_diff_of(&diff, "signals.txt");
    ui.start_comment(&diff, "signals.txt", 2);
    let text = format!("See {}", protocol::link::Link::Workspace(workspace));
    ui.paste_text(&text);
    assert!(ui.has(("prompt-link", 4usize)));
    ui.press("backspace");
    assert_eq!(ui.cx.read_entity(&diff.comments, |f, cx| f.writing(cx).unwrap().text), "See ");
    ui.press("secondary-z");
    ui.press("enter");
    ui.wait("the comment with its address", |ui| ui.comments(&diff).iter().any(|c| c.text == text));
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
    assert_eq!(ui.cx.read_entity(&diff.comments, |f, cx| f.writing(cx).unwrap().text), "Please");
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
    let (_fake, mut ui, diff, _) = open_diff(cx, A_PATCH, Some(("a.txt", "one\n")));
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
    let (_fake, mut ui, diff, _) = open_diff(cx, A_PATCH, Some(("a.txt", "one\n")));
    let engine = ready(&mut ui);
    ui.open_diff_of(&diff, "a.txt");
    ui.start_comment(&diff, "a.txt", 2);
    hold_option_space(&mut ui);
    let audio = engine.saying("fix the test. / in hub");
    hear(&mut ui, &audio);
    hearing(&mut ui, "in");

    ui.press("secondary-w");
    let_go(&mut ui);

    assert!(
        !ui.cx.read_entity(&diff.comments, |f, cx| f.draft.as_ref().unwrap().editor.dictation.read(cx).is_dictating())
    );
    assert_eq!(ui.cx.read_entity(&diff.comments, |f, cx| f.writing(cx).unwrap().text), "Fix the test.");
    ui.open_diff_of(&diff, "a.txt");
    assert!(live(&mut ui).is_none());
    assert!(ui.has("save-comment"));
}

fn a_refreshable_file() -> (ChangedFile, WorkerReads) {
    let a_file = ChangedFile {
        path: "a.txt".to_string(),
        from: None,
        status: ChangeStatus::Modified,
        lines: Some(LineCounts { added: 2, removed: 0 }),
        version: None,
        name_not_utf8: false,
    };
    let base_commit = CommitId::from(BASE_COMMIT);
    let patch = FileDiff {
        base_commit: base_commit.clone(),
        version: None,
        body: FileDiffBody::Patch { patch: A_PATCH.to_string(), next_line: None },
    };
    let unchanged = FileDiff { base_commit, version: None, body: FileDiffBody::Unchanged };
    let mut reads = WorkerReads::default();
    reads.file_diffs.insert(
        (ChangedFileAt { path: "a.txt".to_string(), untracked: false }, 0),
        vec![patch.clone(), unchanged, patch],
    );
    (a_file, reads)
}

#[gpui_kit::test]
fn a_refresh_that_removes_the_diff_ends_dictation_in_its_retained_comment(cx: &mut TestAppContext) {
    let (a_file, reads) = a_refreshable_file();
    let (hub, mut ui, diff, workspace) = open_on_changes(cx, |hub, workspace| {
        hub.set_base_file("a.txt", FileContents::Text { text: "one\n".to_string(), version: None });
        hub.set_worker_reads(workspace, reads);
        hub.observe(changes_of(workspace, vec![a_file.clone()]));
    });
    let engine = ready(&mut ui);
    ui.open_diff_of(&diff, "a.txt");
    ui.start_comment(&diff, "a.txt", 2);
    hold_option_space(&mut ui);
    let audio = engine.saying("fix the test. / in hub");
    hear(&mut ui, &audio);
    hearing(&mut ui, "in");

    hub.observe(changes_of(&workspace, Vec::new()));
    ui.wait("the comment to leave the refreshed diff", |ui| {
        ui.cx.read_entity(&diff.file, |f, cx| f.file(cx).is_none()) && !ui.has(dictation_ui::STOP)
    });

    assert!(
        !ui.cx.read_entity(&diff.comments, |f, cx| f.draft.as_ref().unwrap().editor.dictation.read(cx).is_dictating())
    );
    let_go(&mut ui);
    assert_eq!(ui.cx.read_entity(&diff.comments, |f, cx| f.writing(cx).unwrap().text), "Fix the test.");
    hub.observe(changes_of(&workspace, vec![a_file]));
    ui.wait("the retained comment to return", |ui| {
        ui.has("save-comment") && ui.cx.read_entity(&diff.file, |f, _| f.is_ready())
    });
    assert!(live(&mut ui).is_none());
    assert!(
        ui.cx.read_entity(&diff.comments, |f, cx| f.draft.as_ref().unwrap().editor.dictation.read(cx).can_dictate(cx)),
        "the returned comment is enabled"
    );
    let field = ui
        .cx
        .update_window(ui.handle, |_, window, _| window.within("comment-draft").find("input-state").bounds().center());
    ui.click_at(field.unwrap());
    assert!(
        ui.cx
            .update_window(ui.handle, |_, window, cx| {
                diff.comments.read(cx).draft.as_ref().unwrap().editor.input.focus_handle(cx).is_focused(window)
            })
            .unwrap()
    );
    hold_option_space(&mut ui);
    assert!(
        ui.cx.read_entity(&diff.comments, |f, cx| f.draft.as_ref().unwrap().editor.dictation.read(cx).is_dictating()),
        "the first press after the comment returns starts recording"
    );
    hear(&mut ui, &audio);
    hearing(&mut ui, "in");
    ui.press("alt-escape");
}
