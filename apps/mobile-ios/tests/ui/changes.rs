#![cfg(test)]

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, BackGesturePhase, TestAppContext, TouchPhase, point, px};
use protocol::client::{ApiError, ClientRequest, ErrorCode};
use protocol::model::{CommitId, FileContents, GitDiff, SessionStatus};
use test_hub::TestHub;

use crate::support::{Phone, a_workspace};

const TWO_EDITS: &str = "diff --git a/src/row.rs b/src/row.rs
--- a/src/row.rs
+++ b/src/row.rs
@@ -1,2 +1,2 @@
 fn row() {
-    let n = 1;
+    let n = 2;
@@ -11,2 +11,2 @@
-    show();
+    show(n);
 }
";

const BINARY: &str = "diff --git a/src/icon.png b/src/icon.png
Binary files a/src/icon.png and b/src/icon.png differ
";

fn one_edit() -> &'static str {
    TWO_EDITS.split_once("@@ -11").unwrap().0
}

fn changes(patch: &str) -> GitDiff {
    GitDiff {
        base_commit: CommitId::from("3f4c19c8a2d1e0b7f6a5c4d3e2f1a0b9c8d7e6f5"),
        patch: patch.into(),
        truncated: false,
    }
}

/// Tap twice before the test executor gets to run the background file read.
fn open_and_return_immediately(phone: &mut Phone<'_>) {
    phone.cx.update_window(phone.handle, |_, window, cx| window.click("changed-1", cx)).unwrap();
    phone
        .cx
        .update_window(phone.handle, |_, window, cx| {
            window.render_frame(cx);
            window.click("diff-chat", cx);
        })
        .unwrap();
    phone.frame();
}

#[gpui_kit::test]
fn files_are_read_one_at_a_time_and_a_trip_to_chat_keeps_the_draft_and_the_edit(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    hub.chat(&workspace.id, SessionStatus::Idle, vec![]);
    let asked = hub.asked();
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    assert!(!phone.has("changes"));
    hub.set_diff(&workspace.id, changes(&format!("{TWO_EDITS}{BINARY}")));
    let text = format!("fn row() {{\n    let n = 1;\n{}    show();\n}}\n", "    do_work();\n".repeat(8));
    hub.set_base_file("src/row.rs", FileContents::Text { text, version: None });
    phone.wait("the workspace changes", |p| p.has("changes"));
    phone.type_into("composer", "Check the badge too");
    phone.tap("changes");
    assert!(phone.has("changed-1"));
    assert_eq!(asked.count("workspace_file_diff"), 0);
    phone.tap("folder-src");
    assert!(!phone.has("changed-1"));
    phone.tap("folder-src");
    open_and_return_immediately(&mut phone);
    assert_eq!(asked.count("workspace_file_diff"), 1);
    assert_eq!(asked.count("workspace_file_open_at"), 0);
    phone.tap("changes");
    phone.wait("the file and the lines it leaves out", |p| p.has("diff-fold-3") && p.has("Edit 1 of 2"));
    assert_eq!(asked.count("workspace_file_open_at"), 1);
    assert_eq!(asked.count("workspace_diff"), 0);

    phone.tap("diff-fold-3");
    phone.wait("the unchanged lines opened", |p| !p.has("diff-fold-3") && p.has("diff-lines"));
    phone.tap("Next edit");
    assert!(phone.has("Edit 2 of 2"));
    phone.tap("diff-chat");
    assert_eq!(phone.typed(), "Check the badge too");
    phone.tap("changes");
    assert!(phone.has("Edit 2 of 2"));
    assert!(!phone.has("diff-fold-3"));
    assert_eq!(asked.count("workspace_file_diff"), 1);
    phone.tap("Previous edit");
    assert!(phone.has("Edit 1 of 2"));
    phone.tap("Previous file");
    phone.wait("the binary file", |p| p.has("diff-binary") && p.has("File 1 of 2"));
    phone.tap("Next file");
    phone.wait("row.rs again", |p| p.has("diff-lines") && p.has("File 2 of 2"));
    phone.swipe_back(BackGesturePhase::Committed);
    phone.wait("the list", |p| p.has("changes-filter"));
    phone.tap("folder-src");
    phone.type_into("changes-filter", "SRC/row");
    assert!(phone.has("changed-1") && !phone.has("changed-0"));
    phone.tap("changed-1");
    assert!(phone.has("File 1 of 1"));
    phone.tap("back");
    assert!(!phone.has("changed-0"));
    phone.tap("back");
    assert_eq!(phone.typed(), "Check the badge too");
    hub.set_diff(&workspace.id, changes(""));
    phone.wait("a clean workspace", |p| !p.has("changes"));
    hub.set_diff(&workspace.id, changes(BINARY));
    phone.wait("one new change", |p| p.has("changes"));
    phone.tap("changes");
    phone.wait("the single file despite the earlier filter", |p| p.has("diff-binary"));
}

#[gpui_kit::test]
fn the_file_arrows_stay_under_your_thumb_as_the_edit_arrows_come_and_go(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    hub.chat(&workspace.id, SessionStatus::Idle, vec![]);
    let mut patch = String::new();
    for i in 1..=9 {
        patch.push_str(&BINARY.replace("icon.png", &format!("icon-{i}.png")));
    }
    patch.push_str(TWO_EDITS);
    patch.push_str(&one_edit().replace("row.rs", "view.rs"));
    hub.set_diff(&workspace.id, changes(&patch));
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    phone.wait("changes", |p| p.has("changes"));
    phone.tap("changes");
    phone.tap("changed-8");
    phone.wait("the ninth file", |p| p.has("diff-binary") && p.has("File 9 of 11"));

    // Draw the current frame without letting the test executor finish a pending file read.
    let arrows = |phone: &mut Phone<'_>| {
        phone
            .cx
            .update_window(phone.handle, |_, window, cx| {
                window.render_frame(cx);
                [window.find("Previous file").bounds(), window.find("Next file").bounds()]
            })
            .unwrap()
    };
    let before = arrows(&mut phone);
    let next = before[1].center();
    phone.touch(TouchPhase::Started, next);
    phone.touch(TouchPhase::Ended, next);
    let loading = arrows(&mut phone);
    phone.wait("two edits", |p| p.has("Edit 1 of 2"));
    assert_eq!(arrows(&mut phone), before);
    assert_eq!(loading, before);
    assert!(phone.bounds("Next edit").right() <= before[0].left());

    phone.touch(TouchPhase::Started, next);
    phone.touch(TouchPhase::Ended, next);
    phone.wait("the last file", |p| p.has("File 11 of 11") && p.has("diff-lines"));
    assert!(!phone.has("Next edit"));
    assert_eq!(arrows(&mut phone), before);
}

#[gpui_kit::test]
fn one_file_opens_directly_and_keeps_up_with_what_the_workspace_changes(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    hub.chat(&workspace.id, SessionStatus::Idle, vec![]);
    hub.set_diff(&workspace.id, changes(BINARY));
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    phone.wait("one changed file", |p| p.has("changes"));
    phone.tap("changes");
    phone.wait("the file without going through a list", |p| p.has("diff-binary"));

    hub.set_diff(&workspace.id, changes(TWO_EDITS));
    phone.wait("the list after the file disappeared", |p| p.has("changed-0"));
    phone.tap("changed-0");
    phone.wait("the new file", |p| p.has("Edit 1 of 2"));
    let mut updated = changes(one_edit());
    updated.base_commit = CommitId::from("ef4c19c8a2d1e0b7f6a5c4d3e2f1a0b9c8d7e6f5");
    hub.set_diff(&workspace.id, updated);
    phone.wait("the same file with one edit", |p| p.has("diff-lines") && !p.has("Next edit"));
    hub.wire().refuse(
        |request| matches!(request, ClientRequest::WorkspaceFileDiff(_)),
        ApiError::new(ErrorCode::Unavailable, "couldn't read the file"),
    );
    hub.set_diff(&workspace.id, changes(TWO_EDITS));
    phone.wait("the failed read in place of the old patch", |p| p.has("diff-failed") && !p.has("diff-lines"));
    hub.set_diff(&workspace.id, changes(&TWO_EDITS.replace("src/row.rs", "src/other.rs")));
    phone.wait("back to the list", |p| p.has("changes-filter"));
}

#[gpui_kit::test]
fn scrolling_through_the_code_moves_the_edit_arrows_with_it(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = a_workspace(&hub);
    hub.chat(&workspace.id, SessionStatus::Idle, vec![]);
    let body = format!("{}{}", "-removed\n".repeat(20), "+added\n".repeat(20));
    let patch = format!("{TWO_EDITS}@@ -23,20 +23,20 @@\n{body}");
    let text = format!(
        "fn row() {{\n    let n = 1;\n{}    show();\n}}\n{}{}end\n",
        "\n".repeat(8),
        "\n".repeat(10),
        "removed\n".repeat(20)
    );
    hub.set_base_file("src/row.rs", FileContents::Text { text, version: None });
    hub.set_diff(&workspace.id, changes(&patch));
    let mut phone = Phone::open_on(cx, &hub);
    phone.open_chat(&workspace);
    phone.wait("changes", |p| p.has("changes"));
    phone.tap("changes");
    phone.wait("the first edit", |p| p.has("Edit 1 of 3") && p.has("diff-fold-3"));
    let middle = phone.bounds("diff-lines").center();
    let distance = point(px(0.0), px(235.0));
    phone.touch(TouchPhase::Started, middle + distance);
    phone.touch(TouchPhase::Moved, middle - distance);
    phone.touch(TouchPhase::Ended, middle - distance);
    phone.frame();
    assert!(phone.has("Edit 3 of 3"));
    let before = phone.bounds("diff-fold-43");
    phone.tap("diff-chat");
    phone.tap("changes");
    assert_eq!(phone.bounds("diff-fold-43"), before);
    phone.tap("Previous edit");
    assert!(phone.has("Edit 2 of 3"));
}
