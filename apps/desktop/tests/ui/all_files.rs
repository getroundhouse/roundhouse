//! The app decides what the window shows of a worktree, so most open on a fake hub holding a made-up worktree. What's
//! read again once the worktree changes, and what's opened as the hub goes, need the real ones.

#![cfg(test)]

use std::fmt::Write as _;

use client_core::fake_hub::World;
use desktop::app::Linking;
use desktop::file_view::FileView;
use desktop::workspace_pane::{Opened, Showing};
use gpui_kit::base::test_support::texts;
use gpui_kit::{AppContext as _, Entity, SharedString, TestAppContext};
use protocol::model::{CommitId, FileContents, GitDiff, SessionStatus, WorkspaceId, WorktreeFiles};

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
        world.worktree_files.insert(path.to_string(), FileContents::Text { text });
    }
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
pub(crate) const LONG: usize = 300;

fn paragraphs(count: usize) -> String {
    (1..=count).fold(String::new(), |mut text, ix| {
        _ = write!(text, "Paragraph **{ix}**.\n\n");
        text
    })
}

fn show_all_files(ui: &mut Ui<'_>) {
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

#[spec_link::spec("files/all-files.md", "the-files-show-in-folders-which-start-closed")]
#[gpui_kit::test]
fn all_files_lists_the_worktree_in_folders_that_start_closed(cx: &mut TestAppContext) {
    let (_hub, mut ui, _) = browsing_on_a_fake_hub(cx);
    assert!(ui.has("all-folder-src") && !ui.has("all-file-src/lib.rs"));

    ui.click("all-folder-src");

    assert!(ui.has("all-folder-src/app") && ui.has("all-file-src/lib.rs"));
    assert!(!ui.has("all-file-src/app/view.rs"), "a folder inside stays closed");
    assert!(!ui.has("changed-files"), "in place of the changes");
}

#[spec_link::spec(
    "files.md",
    "clicking-a-file-in-all-files-shows-it-as-it-is-in-the-worktree-in-the-workspace-s-file-tab"
)]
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

#[spec_link::spec(
    "files.md",
    "clicking-a-file-in-all-files-shows-it-as-it-is-in-the-worktree-in-the-workspace-s-file-tab"
)]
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

#[spec_link::spec(
    "files.md",
    "a-file-open-in-the-file-tab-is-read-again-when-the-agent-s-turn-ends-even-while-you-look-at-something-else"
)]
#[spec_link::spec(
    "files/all-files.md",
    "while-all-files-shows-its-list-is-read-again-each-time-the-workspace-shows-and-when-the-agent-s-turn-ends-while-you-re-looking-at-the-workspace"
)]
#[gpui_kit::test]
fn a_turn_s_end_reads_the_files_and_the_one_shown_again(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = browsing(cx, &stack);
    open_lib(&mut ui);
    let chat = ui.active_chat();
    ui.show_chat(&chat);

    ui.have_the_agent_run("echo '// more' >> src/lib.rs && echo new > new.txt");
    ui.wait("the turn to end", |ui| ui.session_status() == Some(SessionStatus::Idle) && ui.has("all-file-new.txt"));

    ui.wait("the file to show what changed", |ui| shown_text(ui).as_deref() == Some("mod app;\n// more\n"));
}

/// Another app in front is one way not to be looking at the workspace, and another workspace showing is the other.
#[spec_link::spec(
    "files/all-files.md",
    "when-an-agent-s-turn-ends-in-a-workspace-you-aren-t-looking-at-all-files-catches-up-the-next-time-you-look-if-it-shows-then"
)]
#[gpui_kit::test]
fn a_turn_s_end_behind_another_app_lists_the_files_once_the_window_is_in_front(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = browsing(cx, &stack);
    open_lib(&mut ui);
    let chat = ui.active_chat();
    ui.show_chat(&chat);
    ui.send_to_back();

    ui.have_the_agent_run("echo '// more' >> src/lib.rs && echo new > new.txt");
    // The file the file tab holds is read again at the turn's end, whether or not the window is in front.
    ui.wait("the turn's end", |ui| shown_text(ui).as_deref() == Some("mod app;\n// more\n"));
    crate::catching_up::throughout(&mut ui, "not listed while another app is in front", |ui| {
        !ui.has("all-file-new.txt")
    });
    ui.bring_to_front();

    ui.wait("the new file, listed once the window is in front", |ui| ui.has("all-file-new.txt"));
}

fn painted(ui: &mut Ui<'_>, said: &str) -> bool {
    ui.frame();
    let found = |window: &mut gpui_kit::Window| texts(window).iter().any(|text| text.visible() && text.text() == said);
    ui.cx.update_window(ui.handle, |_, window, _| found(window)).unwrap()
}

/// The agent adds to a long file whose end is in view. A code file's lines stay in the viewer they were in, which keeps
/// the line at the top, as its tests in `code-view` say. A rendered Markdown file's end stays in view.
#[spec_link::spec(
    "files.md",
    "a-file-open-in-the-file-tab-is-read-again-when-the-agent-s-turn-ends-even-while-you-look-at-something-else"
)]
#[gpui_kit::test]
fn a_file_read_again_stays_scrolled_where_it_was(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = browsing(cx, &stack);
    let worktree = ui.worktree(ui.view().selected().unwrap());
    let numbered = |said: &str, between: &str| Vec::from_fn(300, |n| format!("{said} {}.", n + 1)).join(between);
    std::fs::write(worktree.join("long.rs"), numbered("// Line", "\n") + "\n").unwrap();
    std::fs::write(worktree.join("long.md"), numbered("Paragraph", "\n\n") + "\n").unwrap();
    list_again(&mut ui, "long.md");
    let chat = ui.active_chat();
    let lines = |ui: &Ui<'_>| {
        let view = viewer(ui);
        ui.cx.update(|cx| view.read(cx).lines_shown(cx)).map(|lines| lines.entity_id())
    };

    ui.click("all-file-long.rs");
    ui.wait("its lines", |ui| lines(ui).is_some());
    let before = lines(&ui);
    agent_adds(&mut ui, &chat, "// Line 301.", "long.rs");
    let after = lines(&ui);
    ui.click("all-file-long.md");
    ui.wait("its start", |ui| painted(ui, "Paragraph 1."));
    let middle = ui.bounds("open-file").center();
    ui.click_at(middle);
    ui.press("end");
    ui.wait("its end", |ui| painted(ui, "Paragraph 300."));
    agent_adds(&mut ui, &chat, "Paragraph 301.", "long.md");

    assert_eq!(after, before, "the code file's lines are in the viewer they were in");
    // The paragraph added runs on from the last, which it follows with no blank line.
    ui.wait("its end, still in view", |ui| painted(ui, "Paragraph 299."));
    assert!(!painted(&mut ui, "Paragraph 1."), "the Markdown file isn't back at its start");
}

/// Has the agent add `line` to the end of `file`, and comes back to the file once it's read again.
fn agent_adds(ui: &mut Ui<'_>, chat: &protocol::model::SessionId, line: &str, file: &str) {
    ui.show_chat(chat);
    ui.have_the_agent_run(&format!("echo '{line}' >> {file}"));
    ui.wait("the file, read again", |ui| shown_text(ui).is_some_and(|text| text.contains(line)));
    ui.click("show-file-tab");
}

fn list_again(ui: &mut Ui<'_>, file: &str) {
    ui.click("sidebar-tab-all-files");
    ui.wait("the files to be listed again", |ui| ui.has(SharedString::from(format!("all-file-{file}"))));
}

/// Each step writes what only it waits for.
#[spec_link::spec(
    "files/all-files.md",
    "while-all-files-shows-its-list-is-read-again-each-time-the-workspace-shows-and-when-the-agent-s-turn-ends-while-you-re-looking-at-the-workspace"
)]
#[spec_link::spec(
    "files/all-files.md",
    "a-folder-git-ignores-whole-such-as-target-or-node-modules-is-read-only-when-it-s-opened"
)]
#[spec_link::spec("files/all-files.md", "the-files-show-in-folders-which-start-closed")]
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

pub(crate) fn rendered(ui: &Ui<'_>) -> Option<String> {
    ui.cx.read_entity(&viewer(ui), FileView::rendered)
}
