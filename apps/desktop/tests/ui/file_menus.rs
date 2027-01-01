#![cfg(test)]

use std::path::PathBuf;

use desktop::system_opens::{opened_with_system, shown_in_folder};
use desktop_scenes::support::MENU;
use gpui_kit::{AppContext as _, ElementId, TestAppContext};
use protocol::fixtures::question;
use protocol::model::{CommitId, GitDiff, WorkspaceId};
use test_hub::events::{text, user_prompt};
use test_hub::{TestHub, Turn};

use crate::all_files::{browsing_on_a_hub, shown_text};
use crate::file_links::listed;
use crate::questions::queue_questions;
use crate::support::{Ui, one_chat, open_on_the_chat, scripted_workspace, sidebar_row};

const SHOW_IN_FOLDER: &str = if cfg!(target_os = "windows") {
    "Show in File Explorer"
} else if cfg!(target_os = "linux") {
    "Show in file manager"
} else {
    "Show in Finder"
};
const DEFAULT_APP: &str = "Open in default app";

fn copied(ui: &Ui<'_>) -> Option<String> {
    ui.cx.read_from_clipboard().and_then(|item| item.text())
}

fn marked(ui: &Ui<'_>) -> Option<String> {
    let pane = ui.pane().unwrap();
    ui.cx.read_entity(&pane, |pane, cx| pane.diff.as_ref()?.all_files.read(cx).marked()).map(String::from)
}

fn file_tab(ui: &Ui<'_>) -> Option<String> {
    ui.cx.read_entity(&ui.pane().unwrap(), |pane, _| pane.file_tab().map(String::from))
}

fn on_another_machine(hub: &TestHub, workspace: &WorkspaceId) {
    hub.update_workspace(workspace, |w| w.provider = "remote".into());
}

#[gpui_kit::test]
fn a_file_and_a_folder_in_all_files_are_copied_by_path_and_shown_to_this_computers_apps(cx: &mut TestAppContext) {
    let (_hub, mut ui, _) = browsing_on_a_hub(cx);
    let workspace = ui.view().selected().cloned().unwrap();
    let full = ui.worktree(&workspace).join("a.txt");

    ui.right_click("all-file-a.txt");
    let file = ["Open file", "Add to prompt", "Copy path", "Copy full path", SHOW_IN_FOLDER, DEFAULT_APP];
    assert_eq!(ui.labels_in(MENU), file);
    ui.click_menu_item("Copy path");
    assert_eq!(copied(&ui).as_deref(), Some("a.txt"));
    ui.right_click("all-file-a.txt");
    ui.click_menu_item("Copy full path");
    assert_eq!(copied(&ui).map(PathBuf::from), Some(full.clone()));
    ui.right_click("all-file-a.txt");
    ui.click_menu_item(SHOW_IN_FOLDER);
    ui.right_click("all-file-a.txt");
    ui.click_menu_item(DEFAULT_APP);
    assert_eq!(ui.cx.update(|cx| (shown_in_folder(cx), opened_with_system(cx))), (vec![full.clone()], vec![full]));
    assert_eq!(file_tab(&ui), None, "none of them opens it here");

    ui.right_click("all-folder-src");
    assert_eq!(ui.labels_in(MENU), ["Add to prompt", "Copy path", "Copy full path", SHOW_IN_FOLDER]);
    ui.press("escape");
    ui.click("all-folder-src");
    ui.right_click("all-file-src/lib.rs");
    ui.click_menu_item("Open file");
    ui.wait("the file", |ui| shown_text(ui).as_deref() == Some("mod app;\n"));
}

#[gpui_kit::test]
fn adding_to_the_prompt_writes_the_path_at_the_caret_and_leaves_the_keys_in_the_composer(cx: &mut TestAppContext) {
    let (_hub, mut ui, _) = browsing_on_a_hub(cx);
    ui.wait_for_editable_draft();
    ui.click("composer");
    ui.input("Read now");
    for _ in "now".chars() {
        ui.press("left");
    }

    ui.click("all-folder-src");
    ui.right_click("all-file-src/lib.rs");
    ui.click_menu_item("Add to prompt");
    ui.wait("the path in the prompt", |ui| ui.composer_text() == "Read src/lib.rs now");

    ui.press("secondary-f");
    ui.wait("the keys in the find bar", |ui| ui.has("find-bar"));
    ui.right_click("all-folder-src");
    ui.click_menu_item("Add to prompt");
    ui.wait("the folder after it", |ui| ui.composer_text() == "Read src/lib.rs src/ now");
    ui.input("and ");
    assert_eq!(ui.composer_text(), "Read src/lib.rs src/ and now");
}

#[gpui_kit::test]
fn a_file_waits_for_the_question_in_the_composers_place_before_its_added_to_the_prompt(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    hub.set_worktree(listed(&["a.txt"], &[]));
    ui.click("sidebar-tab-all-files");
    ui.wait("the files", |ui| ui.has("all-file-a.txt"));
    queue_questions(&hub, vec![question("Red or blue?", &["Red", "Blue"], false)]);
    ui.click("composer");
    ui.ask("ask:Red or blue?");

    ui.right_click("all-file-a.txt");
    ui.click_menu_item("Add to prompt");

    let why = "Answer what the agent is asking, then add the file again.";
    ui.wait("why not", |ui| ui.view().latest_error() == Some(why));
    assert_eq!(ui.composer_text(), "", "nothing's written where it can't be seen");
}

/// Changes lists one file it edits, one in a folder and one it deletes.
fn reviewing(cx: &mut TestAppContext) -> (TestHub, Ui<'_>) {
    let patch = "diff --git a/src/lib.rs b/src/lib.rs
index 5626abf..814f4a4 100644
--- a/src/lib.rs
+++ b/src/lib.rs
@@ -1 +1,2 @@
 one
+two
diff --git a/old.txt b/old.txt
deleted file mode 100644
index 5d6e7f8..0000000
--- a/old.txt
+++ /dev/null
@@ -1 +0,0 @@
-gone
";
    let hub = TestHub::new();
    let workspace = hub.workspace(&hub.project("signals"), "ledger");
    hub.chat(&workspace, Turn::Idle, Vec::new());
    let base_commit = CommitId::from("3f4c19c8a2d1e0b7f6a5c4d3e2f1a0b9c8d7e6f5");
    hub.set_diff(&workspace, GitDiff { base_commit, patch: patch.into(), truncated: false });
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("a workspace", |ui| ui.view().selected().is_some() && ui.pane().is_some());
    ui.open_changes();
    ui.wait("the changed files", |ui| ui.has("file-src/lib.rs") && ui.has("file-old.txt"));
    (hub, ui)
}

#[gpui_kit::test]
fn a_changed_file_opens_as_its_diff_or_whole_and_a_deleted_one_offers_only_what_it_still_has(cx: &mut TestAppContext) {
    use desktop::workspace_pane::Opened;
    let (_hub, mut ui) = reviewing(cx);
    let opened = |ui: &Ui<'_>| ui.cx.read_entity(&ui.pane().unwrap(), |pane, _| pane.file_tab_opened());

    ui.right_click("file-src/lib.rs");
    let rows = [
        "Open diff",
        "Open file",
        "Show in All files",
        "Add to prompt",
        "Copy path",
        "Copy full path",
        SHOW_IN_FOLDER,
        DEFAULT_APP,
    ];
    assert_eq!(ui.labels_in(MENU), rows);
    ui.click_menu_item("Open file");
    ui.wait("the file", |ui| file_tab(ui).as_deref() == Some("src/lib.rs"));
    assert_eq!(opened(&ui), Some(Opened::File));
    ui.right_click("file-src/lib.rs");
    ui.click_menu_item("Open diff");
    ui.wait("its diff", |ui| matches!(opened(ui), Some(Opened::Diff { .. })));

    ui.right_click("file-old.txt");
    assert_eq!(ui.labels_in(MENU), ["Open diff", "Add to prompt", "Copy path", "Copy full path"]);
}

#[gpui_kit::test]
fn a_chip_finds_its_file_in_the_worktree_and_on_another_machine_leaves_out_this_computers_apps(
    cx: &mut TestAppContext,
) {
    let reply = "[the lines](src/app/view.rs:1), [the build](build/out/), [the top](./) and \
                 [the skill](/home/ada/skills/SKILL.md)";
    // Each is known by where its link is in the reply.
    let in_the_reply = |path: &str| {
        let link = reply[..reply.find(path).unwrap()].rfind('[').unwrap();
        ElementId::NamedInteger(format!("file-link/{path}").into(), u64::try_from(link).unwrap())
    };
    let (hub, chat) = one_chat(Turn::Idle, Vec::new());
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.click("toggle-diff");
    let workspace = hub.workspace(&hub.projects()[0].id, "finding");
    hub.chat(&workspace, Turn::Idle, vec![user_prompt("Where is it?"), text("msg-1", reply)]);
    hub.set_worktree(listed(&["src/app/view.rs"], &["build"]));
    hub.set_worktree_folder("build", listed(&[], &["build/out"]));
    hub.set_worktree_folder("build/out", listed(&["build/out/app.txt"], &[]));
    on_another_machine(&hub, &workspace);
    ui.wait("its row", |ui| ui.has(sidebar_row(&workspace)));
    ui.click(sidebar_row(&workspace));
    ui.wait("the chips", |ui| ui.has(in_the_reply("src/app/view.rs")) && ui.has(in_the_reply("build/out/")));

    assert!(ui.cx.read_entity(&ui.pane().unwrap(), |pane, _| pane.diff.is_none()), "the sidebar has never shown here");

    ui.right_click(in_the_reply("src/app/view.rs"));
    let file = ["Open file", "Show in All files", "Add to prompt", "Copy path", "Copy full path"];
    assert_eq!(ui.labels_in(MENU), file);
    ui.click_menu_item("Show in All files");
    ui.wait("the file marked", |ui| marked(ui).as_deref() == Some("src/app/view.rs"));
    assert_eq!(file_tab(&ui), None, "which doesn't open it");
    ui.wait("its row", |ui| ui.has("all-file-src/app/view.rs"));

    ui.right_click(in_the_reply("build/out/"));
    assert_eq!(ui.labels_in(MENU), ["Show in All files", "Add to prompt", "Copy path", "Copy full path"]);
    ui.press("escape");
    ui.right_click(in_the_reply("./"));
    ui.click_menu_item("Copy path");
    assert_eq!(copied(&ui).as_deref(), Some("."));
    ui.right_click(in_the_reply("/home/ada/skills/SKILL.md"));
    assert_eq!(ui.labels_in(MENU), ["Open file", "Add to prompt", "Copy path"], "it isn't in the worktree");
}

#[gpui_kit::test]
fn the_file_tab_finds_its_file_and_closes(cx: &mut TestAppContext) {
    let (_hub, mut ui) = reviewing(cx);
    ui.right_click("file-src/lib.rs");
    ui.click_menu_item("Open diff");
    ui.wait("the file tab", |ui| ui.has("show-file-tab"));

    ui.right_click("show-file-tab");
    let rows =
        ["Show in All files", "Add to prompt", "Copy path", "Copy full path", SHOW_IN_FOLDER, DEFAULT_APP, "Close tab"];
    assert_eq!(ui.labels_in(MENU), rows);
    ui.click_menu_item("Show in All files");
    ui.wait("the file marked", |ui| marked(ui).as_deref() == Some("src/lib.rs"));
    ui.right_click("show-file-tab");
    ui.click_menu_item("Close tab");
    ui.wait("the tab gone", |ui| file_tab(ui).is_none() && !ui.has("show-file-tab"));
}
