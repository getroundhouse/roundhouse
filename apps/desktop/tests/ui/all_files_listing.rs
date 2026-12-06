//! When All files asks for its list, and what it says when the list holds only some of the files. The app decides both,
//! so a fake hub holding a made-up worktree will do.

#![cfg(test)]

use client_core::fake_hub::events::{finished_turn, first_turn, text, user_prompt};
use client_core::fake_hub::{Asked, World};
use gpui_kit::{AppContext as _, SharedString, TestAppContext};
use protocol::model::{SessionStatus, WorkspaceId, WorktreeFiles};

use crate::all_files::{browsing_on_a_fake_hub, shown_text};
use crate::catching_up::throughout;
use crate::support::{FakeHub, Ui};

const NOTE: &str = "There are so many files that some aren't shown";

/// What All files says over its list.
fn note(ui: &Ui<'_>) -> Option<&'static str> {
    let all_files =
        ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.diff.as_ref().map(|d| d.all_files.clone())).unwrap();
    ui.cx.read_entity(&all_files, |all_files, _| all_files.note())
}

fn listed(paths: &[&str], folders: &[&str], truncated: bool) -> WorktreeFiles {
    let strings = |names: &[&str]| Vec::from_iter(names.iter().map(ToString::to_string));
    WorktreeFiles { paths: strings(paths), folders: strings(folders), truncated }
}

/// Two workspaces whose worktree is `worktree`, with `build` in it read when it's opened, and All files showing in one
/// of them. Gives the other.
fn listing(
    cx: &mut TestAppContext,
    worktree: WorktreeFiles,
    build: WorktreeFiles,
) -> (FakeHub, Ui<'_>, Asked, WorkspaceId) {
    let mut world = World::default();
    let asked = world.asked.clone();
    let repo = world.repo("signals");
    let workspaces = ["ledger", "points"].map(|name| world.workspace(&repo, name));
    for workspace in &workspaces {
        world.chat(workspace, SessionStatus::Idle, Vec::new());
    }
    world.worktree = worktree;
    world.worktree_folders.insert("build".to_string(), build);
    let fake = FakeHub::holding(world);
    let mut ui = Ui::open_on(cx, &fake);
    ui.wait("a workspace", |ui| ui.view().selected().is_some() && ui.pane().is_some());
    let showing = ui.view().selected().cloned().unwrap();
    let other = workspaces.into_iter().find(|workspace| *workspace != showing).unwrap();
    ui.click("sidebar-tab-all-files");
    ui.wait("All files to list them", |ui| ui.has("all-file-a.txt"));
    (fake, ui, asked, other)
}

#[spec_link::spec(
    "files/all-files.md",
    "while-all-files-shows-its-list-is-read-again-each-time-the-workspace-shows-and-when-the-agent-s-turn-ends-while-you-re-looking-at-the-workspace"
)]
#[gpui_kit::test]
fn all_files_is_listed_again_each_time_its_workspace_shows(cx: &mut TestAppContext) {
    let (_fake, mut ui, asked, other) = listing(cx, listed(&["a.txt"], &[], false), listed(&[], &[], false));
    let browsed = ui.view().selected().cloned().unwrap();
    ui.click(SharedString::from(format!("workspace-{other}")));
    ui.wait("the other workspace", |ui| ui.view().selected() == Some(&other) && ui.pane().is_some());
    ui.click("sidebar-tab-all-files");
    ui.wait("the other workspace's files", |ui| ui.has("all-file-a.txt"));
    let elsewhere = asked.count("workspace_files");

    ui.click(SharedString::from(format!("workspace-{browsed}")));

    ui.wait("the list, asked for again", |_| asked.count("workspace_files") > elsewhere);
}

#[spec_link::spec(
    "files/all-files.md",
    "a-worktree-with-too-many-files-to-list-shows-only-some-of-them-with-a-note-above-the-list-that-says-so"
)]
#[gpui_kit::test]
fn a_worktree_with_too_many_files_says_some_aren_t_shown(cx: &mut TestAppContext) {
    let (_fake, ui, _, _) = listing(cx, listed(&["a.txt"], &[], true), listed(&[], &[], false));

    assert_eq!(note(&ui), Some(NOTE));
}

#[spec_link::spec(
    "files/all-files.md",
    "a-worktree-with-too-many-files-to-list-shows-only-some-of-them-with-a-note-above-the-list-that-says-so"
)]
#[gpui_kit::test]
fn a_folder_read_when_it_s_opened_with_too_many_files_says_some_aren_t_shown(cx: &mut TestAppContext) {
    let (_fake, mut ui, _, _) = listing(cx, listed(&["a.txt"], &["build"], false), listed(&["build/app"], &[], true));
    let before = note(&ui);

    ui.click("all-folder-build");

    ui.wait("what's in it", |ui| ui.has("all-file-build/app"));
    assert_eq!(before, None);
    assert_eq!(note(&ui), Some(NOTE));
}

/// A turn's end, and nothing else, would ask for the list while it's held.
#[spec_link::spec(
    "files/all-files.md",
    "while-all-files-shows-its-list-is-read-again-each-time-the-workspace-shows-and-when-the-agent-s-turn-ends-while-you-re-looking-at-the-workspace"
)]
#[gpui_kit::test]
fn a_turn_s_end_lists_the_files_again_only_while_all_files_shows(cx: &mut TestAppContext) {
    let mut world = World::default();
    let (asked, following) = (world.asked.clone(), world.following.clone());
    let repo = world.repo("signals");
    let workspace = world.workspace(&repo, "ledger");
    let looked = first_turn(user_prompt("Look around."), [text("msg-1", "Looked."), finished_turn(1, 0.01)]);
    world.chat(&workspace, SessionStatus::Idle, looked);
    world.worktree = listed(&["a.txt"], &[], false);
    let fake = FakeHub::holding(world);
    let mut ui = Ui::open_on(cx, &fake);
    ui.bring_to_front();
    ui.wait("the chat", |ui| ui.assistant_text().contains("Looked."));
    ui.click("sidebar-tab-all-files");
    ui.wait("All files to list them", |ui| ui.has("all-file-a.txt"));
    let mut last = ui.events().last().cloned().unwrap();
    let mut turn = |ui: &mut Ui<'_>, n: usize| {
        following.send_after(&mut last, user_prompt("Again."));
        following.send_after(&mut last, text(&format!("msg-{}", n + 1), &format!("Turn {n}.")));
        following.send_after(&mut last, finished_turn(1, 0.01));
        ui.wait("the turn's end", |ui| ui.assistant_text().contains(&format!("Turn {n}.")));
    };
    let lists = || asked.count("workspace_files");

    let showing = lists();
    turn(&mut ui, 1);
    ui.wait("the list, read again while All files shows", |_| lists() > showing);
    ui.click("sidebar-tab-changes");
    let changes = lists();
    turn(&mut ui, 2);
    throughout(&mut ui, "no list while Changes shows", |_| lists() == changes);
    ui.click("sidebar-tab-all-files");
    ui.wait("the list, read as All files shows again", |_| lists() > changes);
    ui.click("toggle-diff");
    let closed = lists();
    turn(&mut ui, 3);
    throughout(&mut ui, "no list while the sidebar is closed", |_| lists() == closed);
    ui.click("toggle-diff");

    ui.wait("the list, read as the sidebar opens", |_| lists() > closed);
}

/// It can hold hundreds of thousands of files.
#[spec_link::spec(
    "files/all-files.md",
    "a-folder-git-ignores-whole-such-as-target-or-node-modules-is-read-only-when-it-s-opened"
)]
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
