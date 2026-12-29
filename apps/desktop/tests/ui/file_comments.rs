//! File and Diff are two views of one workspace's comments. Exercise the actual editor and gutter in each.

#![cfg(test)]

use desktop::file_comments::Comments;
use gpui_kit::{AppContext as _, SharedString, TestAppContext};
use protocol::client::{ApiError, ClientRequest, ErrorCode};
use protocol::model::{DiffComment, DiffSide, FileContents, LineSpan, SessionStatus};
use scenes::support::chip;
use test_hub::events::{text, user_prompt};

use crate::all_files::{browsing_on_a_hub, open_lib, rendered, shown_text};
use crate::diff_lines::changed_on_a_hub;
use crate::diff_ranges::{drag, release};
use crate::file_lines::lines;
use crate::support::{Ui, one_chat, open_on_the_chat};

fn saved(ui: &Ui<'_>) -> Vec<DiffComment> {
    ui.cx.read_entity(&ui.pane().unwrap(), |pane, cx| pane.diff.as_ref().unwrap().review.read(cx).comments.clone())
}

#[gpui_kit::test]
fn an_unchanged_file_opened_at_a_link_accepts_a_range_without_touching_the_text(cx: &mut TestAppContext) {
    let path = "/workspaces/ledger/stations.txt";
    let events = vec![user_prompt("Where?"), text("msg-1", &format!("[Stations]({path}:2-4)"))];
    let (hub, chat) = one_chat(SessionStatus::Idle, events);
    let source = "North\nWest\nSouth\nEast\nCentral\n";
    hub.set_worktree_file("stations.txt", FileContents::Text { text: source.into(), version: None });
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the link", |ui| ui.has(chip(path)));
    ui.click(chip(path));
    ui.wait("the file", |ui| ui.has("file-lines") && shown_text(ui).as_deref() == Some(source));
    let marked = |ui: &Ui<'_>| ui.cx.read_entity(&lines(ui), |view, _| view.marked());
    assert_eq!(marked(&ui), Some(1..4));

    let start = ui.add_button(0, "new", 4).center();
    let end = ui.add_button(0, "new", 2).center();
    drag(&mut ui, start, end);
    ui.press("escape");
    release(&mut ui, end);
    assert!(!ui.has("save-comment"));

    drag(&mut ui, start, end);
    release(&mut ui, end);
    assert!(ui.has("save-comment"));
    assert_eq!(marked(&ui), None);
    assert!(ui.bounds("comment-draft").top() > start.y);
    ui.input("Are these in order?");
    ui.press("enter");
    ui.wait("a saved comment on unchanged lines", |ui| saved(ui).len() == 1);
    let comment = saved(&ui).remove(0);
    assert_eq!(comment.path, "stations.txt");
    assert_eq!(comment.side, DiffSide::New);
    assert_eq!(comment.range.unwrap().new, Some(LineSpan { first: 2, last: 4 }));
    assert_eq!(shown_text(&ui).as_deref(), Some(source));
    assert_eq!(ui.composer_text(), "");
    ui.click(SharedString::from(format!("add-to-chat-{}", comment.id)));
    ui.frame();
    assert_eq!(ui.composer_text(), "`stations.txt:2-4`: Are these in order?");
}

#[gpui_kit::test]
fn file_and_diff_share_a_draft_and_a_saved_comment_and_all_files_marks_its_closed_folder(cx: &mut TestAppContext) {
    let (_hub, mut ui, _) = browsing_on_a_hub(cx);
    open_lib(&mut ui);
    ui.click("add-comment-new-1");
    ui.input("Explain");
    ui.click("show-workspace-diff");
    ui.wait("the same draft on the diff", |ui| ui.has("diff-lines") && ui.has("save-comment"));
    let comments = ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.diff.as_ref().unwrap().comments.clone());
    assert_eq!(ui.cx.read_entity(&comments, Comments::writing).unwrap().text, "Explain");
    ui.click("save-comment");
    ui.wait("one saved comment", |ui| saved(ui).len() == 1);
    let id = saved(&ui).remove(0).id;
    ui.click("show-current-file");
    ui.wait("the comment on the current file", |ui| {
        ui.has("file-lines") && ui.has(SharedString::from(format!("comment-actions-{id}")))
    });
    ui.click("sidebar-tab-all-files");
    ui.wait("a mark on the file", |ui| ui.has("comments-src/lib.rs"));
    ui.click("all-folder-src");
    assert!(ui.has("comments-src"));
    ui.pick_item(&format!("comment-actions-{id}"), "Edit");
    ui.input(" this");
    ui.press("enter");
    ui.wait("a single edited comment", |ui| saved(ui).iter().any(|c| c.id == id && c.text == "Explain this"));
    ui.pick_item(&format!("comment-actions-{id}"), "Delete");
    ui.wait("the folder mark to disappear", |ui| saved(ui).is_empty() && !ui.has("comments-src"));
}

#[gpui_kit::test]
fn a_range_ending_on_a_deletion_shows_in_file_only_if_it_includes_current_lines(cx: &mut TestAppContext) {
    let patch = "diff --git a/stops.txt b/stops.txt
--- a/stops.txt
+++ b/stops.txt
@@ -1,3 +1,2 @@
 North
-West
 South
";
    let (hub, mut ui, diff, _) = changed_on_a_hub(cx, patch, &[("stops.txt", "North\nWest\nSouth\n".into())]);
    hub.set_worktree_file("stops.txt", FileContents::Text { text: "North\nSouth\n".into(), version: None });
    ui.open_diff_of(&diff, "stops.txt");
    ui.click("diff-unified");
    ui.click("add-comment-old-2");
    ui.input("Removed only");
    ui.press("enter");
    ui.wait("the removed line's comment", |ui| saved(ui).len() == 1);
    let removed = saved(&ui).remove(0).id;
    let start = ui.add_button(0, "new", 1).center();
    let end = ui.add_button(0, "old", 2).center();
    drag(&mut ui, start, end);
    release(&mut ui, end);
    ui.input("Both lines");
    ui.press("enter");
    ui.wait("both comments in the diff", |ui| saved(ui).len() == 2);
    let mixed = saved(&ui).into_iter().find(|c| c.id != removed).unwrap();
    assert_eq!(mixed.side, DiffSide::Old);
    ui.click("show-current-file");
    let actions = SharedString::from(format!("comment-actions-{}", mixed.id));
    ui.wait("the range on the surviving line", |ui| ui.has("file-lines") && ui.has(actions.clone()));
    assert!(!ui.has(SharedString::from(format!("comment-actions-{removed}"))));
    assert!(ui.bounds(actions).top() < ui.add_button(0, "new", 2).top());
}

#[gpui_kit::test]
fn saving_keeps_one_editor_and_a_late_reply_leaves_the_other_devices_draft_alone(cx: &mut TestAppContext) {
    let (hub, mut ui, _) = browsing_on_a_hub(cx);
    let workspace = ui.view().selected().unwrap().clone();
    let other = hub.connect("other").unwrap();
    let held = hub.wire().hold(|r| matches!(r, ClientRequest::CommentAdd(_)));
    open_lib(&mut ui);
    let comments = ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.diff.as_ref().unwrap().comments.clone());
    ui.click("add-comment-new-1");
    ui.input("Explain");
    ui.press("enter");
    ui.wait("a single submission", |_| held.held() == 1);
    ui.press("secondary-a");
    ui.press("secondary-c");
    assert_eq!(ui.cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("Explain"));
    ui.press("backspace");
    ui.press("enter");
    ui.press("escape");
    ui.click("add-comment-new-1");
    ui.wait("the wait explained at the button", |ui| ui.has("tooltip-words"));
    assert!(ui.has("comment-draft"));
    let draft = ui.cx.read_entity(&comments, Comments::writing).unwrap();
    assert_eq!(draft.text, "Explain");
    assert_eq!(held.held(), 1);
    let replacement = protocol::model::CommentDraft { text: "Another question".into(), ..draft };
    other.workspace_comment_draft(&workspace, Some(&replacement)).unwrap();
    ui.wait("the new draft while the old save is pending", |ui| {
        ui.cx.read_entity(&comments, Comments::writing).as_ref() == Some(&replacement)
    });
    assert!(!ui.has("tooltip-words"));
    held.let_go();
    ui.wait("the previous comment saved", |ui| saved(ui).len() == 1);
    ui.wait_for_commands();
    assert_eq!(ui.cx.read_entity(&comments, Comments::writing), Some(replacement));
    assert!(ui.has("save-comment"));
}

#[gpui_kit::test]
fn a_refused_comment_reopens_the_source_without_changing_the_preview_preference(cx: &mut TestAppContext) {
    let path = "/workspaces/ledger/notes.md";
    let reply = format!("[Line]({path}:1)");
    let (hub, chat) = one_chat(SessionStatus::Idle, vec![user_prompt("Where?"), text("msg-1", &reply)]);
    hub.set_worktree_file("notes.md", FileContents::Text { text: "# Heading\n".into(), version: None });
    hub.wire()
        .refuse(|r| matches!(r, ClientRequest::CommentAdd(_)), ApiError::new(ErrorCode::Conflict, "Review paused."));
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let workspace = ui.view().selected().unwrap().clone();
    ui.wait("the line link", |ui| ui.has(chip(path)));
    ui.click(chip(path));
    ui.wait("the source", |ui| ui.has("file-lines"));
    ui.click("add-comment-new-1");
    ui.input("Explain");
    ui.press("enter");
    ui.hover("show-file-tab");
    ui.click("close-file-tab");
    let warning = SharedString::from(format!("comment-warning-{workspace}"));
    ui.wait("the way back", |ui| ui.has(warning.clone()));
    ui.click(warning.clone());
    ui.wait("the draft", |ui| ui.has("copy-comment"));
    ui.click("copy-comment");
    assert_eq!(ui.cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("Explain"));
    ui.click("show-comment");
    ui.wait("the same editor", |ui| ui.has("save-comment") && ui.has("file-lines"));
    ui.click("cancel-comment");
    ui.hover("show-file-tab");
    ui.click("close-file-tab");
    assert!(!ui.has(warning));
    let pane = ui.pane().unwrap();
    ui.cx.update(|cx| pane.update(cx, |pane, cx| pane.open_file("notes.md".into(), cx)));
    ui.wait("the same file in Preview on an ordinary visit", |ui| rendered(ui).is_some());
}

#[gpui_kit::test]
fn a_changed_original_is_visible_but_cannot_be_overwritten(cx: &mut TestAppContext) {
    let (hub, mut ui, _) = browsing_on_a_hub(cx);
    let workspace = ui.view().selected().unwrap().clone();
    open_lib(&mut ui);
    ui.click("add-comment-new-1");
    ui.input("Original");
    ui.press("enter");
    ui.wait("the saved comment", |ui| saved(ui).len() == 1 && !ui.has("comment-draft"));
    let id = saved(&ui).remove(0).id;
    let menu = format!("comment-actions-{id}");
    ui.pick_item(&menu, "Edit");
    ui.input(" with an edit");
    ui.hover("show-file-tab");
    ui.click("close-file-tab");
    hub.connect("other").unwrap().comment_edit(&id, "Changed elsewhere").unwrap();
    let warning = SharedString::from(format!("comment-warning-{workspace}"));
    ui.wait("the changed original on the workspace", |ui| ui.has(warning.clone()));
    ui.click(warning.clone());
    ui.wait("the way back to the edit", |ui| ui.has("show-comment"));
    ui.click("show-comment");
    ui.wait("the newer original below the edit", |ui| {
        ui.has(SharedString::from(menu.clone())) && ui.has("comment-draft")
    });
    assert!(ui.off("save-comment"));
    ui.click("comment-draft");
    ui.press("enter");
    assert!(ui.has("save-comment"));
    ui.click("cancel-comment");
    assert!(!ui.has(warning));
    assert_eq!(saved(&ui)[0].text, "Changed elsewhere");
}

fn refuse_after_closing<'a>(cx: &'a mut TestAppContext) -> (test_hub::TestHub, Ui<'a>) {
    let (hub, mut ui, _) = browsing_on_a_hub(cx);
    hub.wire()
        .refuse(|r| matches!(r, ClientRequest::CommentAdd(_)), ApiError::new(ErrorCode::Conflict, "Review paused."));
    open_lib(&mut ui);
    ui.click("add-comment-new-1");
    ui.input("Explain this change");
    ui.view().drafts().flushed().recv().unwrap();
    let replies = hub.wire().held_replies.clone();
    replies.hold();
    ui.press("enter");
    ui.hover("show-file-tab");
    ui.click("close-file-tab");
    ui.input("Still writing");
    replies.let_go();

    ui.wait("the way back to the failed comment", |ui| ui.has("show-comment-toast"));
    (hub, ui)
}

#[gpui_kit::test]
fn replacing_the_draft_elsewhere_clears_the_notice_and_the_workspace_warning(cx: &mut TestAppContext) {
    let (hub, mut ui) = refuse_after_closing(cx);
    let workspace = ui.view().selected().unwrap().clone();
    let warning = SharedString::from(format!("comment-warning-{workspace}"));
    assert!(ui.has(warning.clone()));
    let comments = ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.diff.as_ref().unwrap().comments.clone());
    let mut draft = ui.cx.read_entity(&comments, Comments::writing).unwrap();
    draft.text = "New question".into();
    hub.connect("other").unwrap().workspace_comment_draft(&workspace, Some(&draft)).unwrap();
    ui.wait("the newer draft", |ui| ui.cx.read_entity(&comments, Comments::writing).as_ref() == Some(&draft));
    assert!(!ui.has("show-comment-toast"));
    assert!(!ui.has(warning));
    assert_eq!(ui.composer_text(), "Still writing");
}

#[gpui_kit::test]
fn an_offscreen_refusal_leaves_chat_in_place_and_the_toast_returns_to_the_draft(cx: &mut TestAppContext) {
    let (_hub, mut ui) = refuse_after_closing(cx);
    assert_eq!(ui.composer_text(), "Still writing");
    ui.click("show-comment-toast");
    ui.wait("the editor on the same lines", |ui| ui.has("save-comment") && ui.has("file-lines"));
    assert!(!ui.has("show-comment-toast"));
    let comments = ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.diff.as_ref().unwrap().comments.clone());
    let draft = ui.cx.read_entity(&comments, Comments::writing).unwrap();
    assert_eq!(draft.text, "Explain this change");
    assert_eq!(draft.line, 1);
    assert_eq!(draft.path, "src/lib.rs");
}
