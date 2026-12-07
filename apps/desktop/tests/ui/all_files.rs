//! The app decides what the window shows of a worktree, so most open on a fake hub holding a made-up worktree. What's
//! read again once the worktree changes, what's opened as the hub goes, and a file typed in reaching the disk, need the
//! real ones.

#![cfg(test)]

use std::fmt::Write as _;

use client_core::fake_hub::World;
use desktop::app::Linking;
use desktop::file_view::FileView;
use desktop::workspace_pane::{Opened, Showing};
use gpui_kit::{AppContext as _, Entity, SharedString, TestAppContext};
use protocol::model::{CommitId, FileContents, GitDiff, SessionStatus, WorkspaceId, WorktreeFiles};
use spec_link::spec;

use crate::file_lines::wait_for_the_keyboard_in_the_lines;
use crate::support::{FakeHub, Stack, Ui};

/// It adds its files but for the folder git ignores.
const PATCH: &str = "diff --git a/.gitignore b/.gitignore
new file mode 100644
index 0000000..1e2f3a4
--- /dev/null
+++ b/.gitignore
@@ -0,0 +1 @@
+build/
diff --git a/src/app/view.rs b/src/app/view.rs
new file mode 100644
index 0000000..2a1b3c4
--- /dev/null
+++ b/src/app/view.rs
@@ -0,0 +1 @@
+fn view() {}
diff --git a/src/lib.rs b/src/lib.rs
new file mode 100644
index 0000000..5d6e7f8
--- /dev/null
+++ b/src/lib.rs
@@ -0,0 +1 @@
+mod app;
";

/// Two files in folders added to the repository's `a.txt`, and a folder git ignores that holds only a folder.
fn browsing<'a>(cx: &'a mut TestAppContext, stack: &Stack) -> Ui<'a> {
    stack.client().repo_add(stack.repo().to_str().unwrap()).unwrap();
    browse(cx, stack)
}

fn browse<'a>(cx: &'a mut TestAppContext, stack: &Stack) -> Ui<'a> {
    let mut ui = Ui::open(cx, stack);
    ui.wait("the repository", |ui| ui.view().records().repos().len() == 1);
    let workspace = ui.new_workspace();
    let worktree = ui.worktree(&workspace);
    std::fs::create_dir_all(worktree.join("src/app")).unwrap();
    std::fs::write(worktree.join("src/app/view.rs"), "fn view() {}\n").unwrap();
    std::fs::write(worktree.join("src/lib.rs"), "mod app;\n").unwrap();
    std::fs::create_dir_all(worktree.join("build/out")).unwrap();
    std::fs::write(worktree.join("build/out/app.txt"), "built\n").unwrap();
    std::fs::write(worktree.join(".gitignore"), "build/\n").unwrap();
    // The summary of the changes, which a click on All files doesn't wait for, so only once they're found is All files
    // the tab clicked after the workspace's first change.
    ui.wait("the changes", |ui| ui.has("file-src/lib.rs"));
    show_all_files(&mut ui);
    ui
}

/// Two workspaces each make that change.
pub(crate) fn browsing_on_a_fake_hub(cx: &mut TestAppContext) -> (FakeHub, Ui<'_>, WorkspaceId) {
    browsing_on_a_fake_hub_with(cx, |_| {})
}

/// As `browsing_on_a_fake_hub`, with what `change` adds to the hub's world, such as files to type in.
pub(crate) fn browsing_on_a_fake_hub_with(
    cx: &mut TestAppContext,
    change: impl FnOnce(&mut World),
) -> (FakeHub, Ui<'_>, WorkspaceId) {
    let strings = |names: &[&str]| Vec::from_iter(names.iter().map(ToString::to_string));
    let listed = |paths: &[&str], folders: &[&str]| WorktreeFiles {
        paths: strings(paths),
        folders: strings(folders),
        truncated: false,
    };
    let mut world = World::default();
    let repo = world.repo("signals");
    let workspaces = ["ledger", "points"].map(|name| world.workspace(&repo, name));
    for workspace in &workspaces {
        world.chat(workspace, SessionStatus::Idle, Vec::new());
        let diff = GitDiff { base_commit: CommitId::from("0000000"), patch: PATCH.to_string(), truncated: false };
        world.diffs.insert(workspace.clone(), diff);
    }
    world.worktree =
        listed(&[".gitignore", "a.txt", "long.md", "notes.md", "src/app/view.rs", "src/lib.rs"], &["build"]);
    world.worktree_folders.insert("build".to_string(), listed(&[], &["build/out"]));
    world.worktree_folders.insert("build/out".to_string(), listed(&["build/out/app.txt"], &[]));
    let files = [("src/lib.rs", "mod app;\n".to_string()), ("build/out/app.txt", "built\n".to_string())];
    let files = files.into_iter().chain([("notes.md", NOTES.to_string()), ("long.md", paragraphs(LONG))]);
    for (path, text) in files {
        world.worktree_files.insert(path.to_string(), FileContents::Text { text, version: None });
    }
    change(&mut world);
    let fake = FakeHub::holding(world);
    let mut ui = Ui::open_on(cx, &fake);
    ui.wait("a workspace", |ui| ui.view().selected().is_some() && ui.pane().is_some());
    let showing = ui.view().selected().cloned().unwrap();
    let other = workspaces.into_iter().find(|w| *w != showing).unwrap();
    show_all_files(&mut ui);
    (fake, ui, other)
}

const NOTES: &str = "# Notes\n\nThe **sidebar** lists them.\n";

/// Far more than the window shows.
const LONG: usize = 300;

fn paragraphs(count: usize) -> String {
    (1..=count).fold(String::new(), |mut text, ix| {
        _ = write!(text, "Paragraph **{ix}**.\n\n");
        text
    })
}

pub(crate) fn show_all_files(ui: &mut Ui<'_>) {
    ui.click("sidebar-tab-all-files");
    ui.wait("All files to list them", |ui| ui.has("all-file-a.txt"));
}

pub(crate) fn viewer(ui: &Ui<'_>) -> Entity<FileView> {
    ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.diff.as_ref().map(|d| d.viewer.clone())).unwrap()
}

pub(crate) fn shown_text(ui: &Ui<'_>) -> Option<String> {
    ui.cx.read_entity(&viewer(ui), FileView::shown_text)
}

fn views(ui: &Ui<'_>) -> (Option<String>, Option<String>) {
    let diff = ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.diff.as_ref().map(|d| d.file.clone())).unwrap();
    let diffed = ui.cx.read_entity(&diff, |f, _| f.path.as_ref().map(ToString::to_string));
    (diffed, ui.cx.read_entity(&viewer(ui), |v, _| v.path.as_ref().map(ToString::to_string)))
}

fn tab(ui: &Ui<'_>) -> (Showing, Option<String>, Option<Opened>) {
    let pane = ui.pane().unwrap();
    ui.cx.read_entity(&pane, |p, _| (p.showing(), p.file_tab().map(String::from), p.file_tab_opened()))
}

pub(crate) fn open_lib(ui: &mut Ui<'_>) {
    ui.click("all-folder-src");
    ui.click("all-file-src/lib.rs");
    ui.wait("the file to show", |ui| shown_text(ui).as_deref() == Some("mod app;\n"));
}

#[gpui_kit::test]
fn all_files_lists_the_worktree_in_folders_that_start_closed(cx: &mut TestAppContext) {
    let (_hub, mut ui, _) = browsing_on_a_fake_hub(cx);
    assert!(ui.has("all-folder-src") && !ui.has("all-file-src/lib.rs"));

    ui.click("all-folder-src");

    assert!(ui.has("all-folder-src/app") && ui.has("all-file-src/lib.rs"));
    assert!(!ui.has("all-file-src/app/view.rs"), "a folder inside stays closed");
    assert!(!ui.has("changed-files"), "in place of the changes");
}

#[gpui_kit::test]
fn a_file_clicked_in_all_files_shows_as_it_is_in_the_file_tab(cx: &mut TestAppContext) {
    let (_hub, mut ui, _) = browsing_on_a_fake_hub(cx);
    let chats = ui.open_chats();

    open_lib(&mut ui);
    assert_eq!(tab(&ui), (Showing::File, Some("src/lib.rs".to_string()), Some(Opened::File)));
    assert_eq!(ui.open_chats(), chats, "it's the file tab, and opens no chat");
    ui.click("sidebar-tab-changes");
    ui.wait("the changes", |ui| ui.has("file-src/lib.rs"));
    ui.click("file-src/lib.rs");

    assert_eq!(
        tab(&ui),
        (Showing::File, Some("src/lib.rs".to_string()), Some(Opened::Diff { untracked: false })),
        "the same tab"
    );
    assert_eq!(views(&ui), (Some("src/lib.rs".to_string()), None), "the diff in place of the file");
}

#[gpui_kit::test]
fn a_file_clicked_in_all_files_takes_the_place_of_a_diff(cx: &mut TestAppContext) {
    let (_hub, mut ui, _) = browsing_on_a_fake_hub(cx);
    ui.click("sidebar-tab-changes");
    ui.wait("the changes", |ui| ui.has("file-src/lib.rs"));
    ui.click("file-src/lib.rs");
    assert_eq!(tab(&ui).2, Some(Opened::Diff { untracked: false }));
    show_all_files(&mut ui);

    open_lib(&mut ui);

    assert_eq!(tab(&ui), (Showing::File, Some("src/lib.rs".to_string()), Some(Opened::File)));
    assert_eq!(views(&ui), (None, Some("src/lib.rs".to_string())), "the file in place of the diff");
}

/// It can hold hundreds of thousands of files.
#[gpui_kit::test]
fn a_folder_git_ignores_is_read_as_it_opens(cx: &mut TestAppContext) {
    let (_hub, mut ui, _) = browsing_on_a_fake_hub(cx);
    assert!(ui.has("all-folder-build") && !ui.has("all-folder-build/out"));

    ui.click("all-folder-build");
    ui.wait("what's in it", |ui| ui.has("all-folder-build/out"));
    assert!(ui.has("all-folder-build"), "it keeps its row, rather than sharing one with the folder in it");
    ui.click("all-folder-build/out");
    ui.wait("what's in that", |ui| ui.has("all-file-build/out/app.txt"));
    ui.click("all-file-build/out/app.txt");

    ui.wait("the file to show", |ui| shown_text(ui).as_deref() == Some("built\n"));
}

/// The composer isn't drawn while the file tab shows a file, so the file has to get the focus.
#[gpui_kit::test]
fn the_window_keys_work_on_a_file_after_coming_back_to_it(cx: &mut TestAppContext) {
    let (_hub, mut ui, other) = browsing_on_a_fake_hub(cx);
    let browsed = ui.view().selected().cloned().unwrap();
    open_lib(&mut ui);
    ui.click(SharedString::from(format!("workspace-{other}")));
    ui.wait("the other workspace", |ui| ui.view().selected() == Some(&other) && ui.pane().is_some());

    ui.click(SharedString::from(format!("workspace-{browsed}")));
    assert_eq!(tab(&ui).0, Showing::File);
    ui.press("ctrl-tab");

    assert_eq!(tab(&ui).0, Showing::Chat, "Ctrl-Tab moved on from the file");
}

/// Through the worker's watch of the worktree, a file written with no turn is read again. One git ignores, which no
/// summary of the changes lists, is read again only as a turn ends, or, where the chat covered it then, as it comes in
/// front.
#[gpui_kit::test]
#[spec("files.md", "a-file-shown-is-read-again-as-it-changes")]
fn the_file_shown_is_read_again_as_it_changes_and_one_git_ignores_as_a_turn_ends(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = browsing(cx, &stack);
    open_lib(&mut ui);
    let worktree = ui.worktree(ui.view().selected().unwrap());
    std::fs::write(worktree.join("src/lib.rs"), "mod app;\nmod more;\n").unwrap();
    ui.wait("the file written", |ui| shown_text(ui).as_deref() == Some("mod app;\nmod more;\n"));

    ui.click("all-folder-build");
    ui.wait("what's in the ignored folder", |ui| ui.has("all-folder-build/out"));
    ui.click("all-folder-build/out");
    ui.wait("what's in the folder in that", |ui| ui.has("all-file-build/out/app.txt"));
    ui.click("all-file-build/out/app.txt");
    ui.wait("the file to show", |ui| shown_text(ui).as_deref() == Some("built\n"));
    let chat = ui.active_chat();
    ui.show_chat(&chat);

    ui.have_the_agent_run("echo more >> build/out/app.txt && echo new > new.txt");
    ui.wait("the turn to end", |ui| ui.session_status() == Some(SessionStatus::Idle) && ui.has("all-file-new.txt"));
    ui.click("show-file-tab");

    ui.wait("the file to show what changed", |ui| shown_text(ui).as_deref() == Some("built\nmore\n"));
}

fn list_again(ui: &mut Ui<'_>, file: &str) {
    ui.click("sidebar-tab-all-files");
    ui.wait("the files to be listed again", |ui| ui.has(SharedString::from(format!("all-file-{file}"))));
}

/// Each step writes what only it waits for.
#[gpui_kit::test]
fn what_s_open_in_all_files_is_read_again_and_stays_open_as_the_worktree_changes(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = browsing(cx, &stack);
    let worktree = ui.worktree(ui.view().selected().unwrap());
    ui.click("all-folder-build");
    ui.wait("what's in the ignored folder", |ui| ui.has("all-folder-build/out"));
    ui.click("all-folder-build/out");
    ui.wait("what's in the folder in that", |ui| ui.has("all-file-build/out/app.txt"));

    std::fs::write(worktree.join("build/out/later.txt"), "later\n").unwrap();
    std::fs::create_dir_all(worktree.join("docs/spec")).unwrap();
    std::fs::write(worktree.join("docs/spec/files.md"), "# Files\n").unwrap();
    list_again(&mut ui, "build/out/later.txt");

    ui.wait("the new folders, sharing a row", |ui| ui.has("all-folder-docs/spec"));
    ui.click("all-folder-docs/spec");
    assert!(ui.has("all-file-docs/spec/files.md"));
    std::fs::write(worktree.join("docs/README.md"), "# Docs\n").unwrap();
    list_again(&mut ui, "docs/README.md");
    assert!(ui.has("all-folder-docs") && ui.has("all-folder-docs/spec"), "the split row is two now");
    assert!(ui.has("all-file-docs/spec/files.md"), "and both folders of the split row stay open");

    ui.click("all-folder-build");
    std::fs::write(worktree.join("build/out/again.txt"), "again\n").unwrap();
    ui.click("all-folder-build");
    ui.wait("what's in the folder left open, now", |ui| ui.has("all-file-build/out/again.txt"));
}

/// It can't be read only because the connection has gone, so it isn't said to be unreadable.
#[gpui_kit::test]
fn what_s_opened_as_the_hub_goes_shows_once_it_s_back(cx: &mut TestAppContext) {
    let mut stack = Stack::new();
    stack.client().repo_add(stack.repo().to_str().unwrap()).unwrap();
    let daemon = stack.without_a_daemon();
    let mut ui = browse(cx, &stack);
    ui.click("all-folder-src");
    let all_files =
        ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.diff.as_ref().map(|d| d.all_files.clone())).unwrap();

    ui.click_and_leave("all-folder-build");
    ui.click_and_leave("all-file-src/lib.rs");
    local_hub::stop_hub(&stack.hub.paths).unwrap();
    ui.wait("the app to find no hub", |ui| matches!(ui.view().linking(), Linking::Failed(_)));

    assert_eq!(ui.view().error.as_deref(), None);
    assert!(ui.cx.read_entity(&all_files, |a, _| a.is_open("build")), "the folder stays open");
    assert_eq!(ui.cx.read_entity(&viewer(&ui), |v, _| v.failure()), None);
    local_hub::connect_or_start(&stack.hub.paths, &daemon, "test").unwrap();
    ui.click("try-hub-again");
    ui.wait("what's in the folder", |ui| ui.has("all-folder-build/out"));
    ui.wait("the file", |ui| shown_text(ui).as_deref() == Some("mod app;\n"));
}

/// Through the hub and the workspace's worker, which writes the file. A save the hub never answers, as it crashes, says
/// so, and keeps what's typed.
#[gpui_kit::test]
#[spec("files/editing.md", "what-s-typed-is-saved-on-s-and-as-the-keyboard-leaves-the-lines")]
#[spec("files/editing.md", "a-save-that-fails-leaves-what-s-typed-and-nothing-is-saved-until-the-person-chooses")]
fn typing_in_a_file_and_cmd_s_change_it_in_the_worktree(cx: &mut TestAppContext) {
    let mut stack = Stack::new();
    stack.client().repo_add(stack.repo().to_str().unwrap()).unwrap();
    // So the app can't start another as it finds this one gone.
    let _daemon = stack.without_a_daemon();
    let mut ui = browse(cx, &stack);
    let file = ui.worktree(ui.view().selected().unwrap()).join("src/lib.rs");
    let on_disk = || std::fs::read_to_string(&file).unwrap();
    open_lib(&mut ui);
    wait_for_the_keyboard_in_the_lines(&mut ui);

    ui.press("end");
    ui.input(" // typed");
    ui.press("secondary-s");

    ui.wait("the file to be saved", |_| on_disk() == "mod app; // typed\n");
    let frozen = ui.freeze_hub(&stack);
    ui.input("!");
    ui.press("secondary-s");
    ui.wait("the save on its way", |ui| saying(ui) == Some("Saving…"));
    frozen.kill();

    let said = "Couldn't save: the connection to the hub was lost";
    ui.wait("the failure", |ui| ui.cx.read_entity(&viewer(ui), |v, _| v.blocked_says()).as_deref() == Some(said));
    assert_eq!(ui.view().error.as_deref(), None);
    assert_eq!(shown_text(&ui).as_deref(), Some("mod app; // typed!\n"));
    assert_eq!(saying(&ui), Some("Not saved"));
    assert_eq!(on_disk(), "mod app; // typed\n");
}

fn saying(ui: &Ui<'_>) -> Option<&'static str> {
    ui.cx.read_entity(&viewer(ui), |viewer, _| viewer.says_of_what_s_typed())
}

/// A Markdown file opens rendered, so a copy has its words and not its marks.
#[gpui_kit::test]
fn a_markdown_file_opens_rendered_and_source_shows_its_lines(cx: &mut TestAppContext) {
    let (_fake, mut ui, _) = browsing_on_a_fake_hub(cx);

    ui.click("all-file-notes.md");
    ui.wait("the file, rendered", |ui| rendered(ui).as_deref() == Some("Notes\n\nThe sidebar lists them."));
    ui.click("file-source");

    assert_eq!(rendered(&ui), None);
    assert_eq!(shown_text(&ui).as_deref(), Some(NOTES));
    ui.click("file-preview");
    ui.wait("the file, rendered again", |ui| rendered(ui).is_some());
}

#[gpui_kit::test]
fn a_long_markdown_file_draws_what_s_in_sight_and_copies_all_of_it(cx: &mut TestAppContext) {
    let (_fake, mut ui, _) = browsing_on_a_fake_hub(cx);

    ui.click("all-file-long.md");

    let copied = (1..=LONG).map(|ix| format!("Paragraph {ix}.")).collect::<Vec<_>>().join("\n\n");
    ui.wait("the file, rendered", |ui| rendered(ui).is_some_and(|rendered| rendered == copied));
    let shown = ui.texts_shown();
    assert!(shown.contains("Paragraph 1. | Paragraph 2."), "{shown}");
    assert!(!shown.contains(&format!("Paragraph {LONG}.")), "{shown}");
}

pub(crate) fn rendered(ui: &Ui<'_>) -> Option<String> {
    ui.cx.read_entity(&viewer(ui), FileView::rendered)
}
