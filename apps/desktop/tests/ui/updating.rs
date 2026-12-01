//! What the app shows about updating itself. Only an app Velopack installed updates for real, so
//! a failure here is made up, and a check finds a build that doesn't update. What the sidebar says of updating is
//! the app's own, so a test of only that opens on a fake hub, with nothing in it. Restarting to update waits for
//! what's on its way to a hub, so a test of that has a real one.

#![cfg(test)]

use client_core::fake_hub::World;
use desktop::app::UpdateQuestion;
use desktop::updates::{Kind, Problem};
use gpui_kit::{App, Bounds, Pixels, TestAppContext};

use crate::menus::{CHECK_FOR_UPDATES, choose};
use crate::support::{FakeHub, Frozen, Stack, Ui, open_on_the_world};

/// The window on a fake hub with nothing in it. The hub goes with the test, so it's returned to be kept.
fn on_a_fake_hub(cx: &mut TestAppContext) -> (FakeHub, Ui<'_>) {
    open_on_the_world(cx, World::default())
}

/// Over the build line, which stays, so its buttons are where they always are.
#[gpui_kit::test]
fn a_downloaded_update_shows_as_a_card_over_the_version(cx: &mut TestAppContext) {
    let (_fake, mut ui) = on_a_fake_hub(cx);
    assert!(ui.has("version"));
    assert!(!ui.has("update-card"));

    ui.cx.update(|cx| desktop::updates::show_ready("9.9.9", cx));

    assert!(ui.has("version"));
    assert!(ui.bounds("update-card").bottom() <= ui.bounds("build-line").top());
}

/// A check under way, what it found, and a failed update each show in the sidebar, and each takes the version's place,
/// in a line that stays as tall, so nothing in the sidebar moves as a check starts and finishes. A long problem is cut
/// short before the buttons, rather than pushing them along, which the gallery's pictures of one show.
#[gpui_kit::test]
fn what_a_check_says_takes_the_versions_place_without_moving_the_sidebar(cx: &mut TestAppContext) {
    let (_fake, mut ui) = on_a_fake_hub(cx);
    let at_rest = Places::of(&mut ui);
    for id in ["checking-for-updates", "update-answer", "update-problem"] {
        assert!(!ui.has(id), "{id} doesn't show before anything is said");
    }

    in_the_versions_place(&mut ui, &at_rest, "checking-for-updates", desktop::updates::show_checking);
    in_the_versions_place(&mut ui, &at_rest, "update-answer", desktop::updates::show_up_to_date);
    in_the_versions_place(&mut ui, &at_rest, "update-problem", |cx| {
        let problem = Problem { kind: Kind::Translocated, detail: "/private/var/folders/AppTranslocation".to_string() };
        desktop::updates::show_problem(problem, cx);
    });
}

/// Where the sidebar's list, the build line and its gear are.
#[derive(Debug, PartialEq)]
struct Places {
    list: Bounds<Pixels>,
    line: Bounds<Pixels>,
    gear: Bounds<Pixels>,
}

impl Places {
    fn of(ui: &mut Ui<'_>) -> Self {
        Self { list: ui.bounds("workspaces-list"), line: ui.bounds("build-line"), gear: ui.bounds("open-settings") }
    }
}

/// Has the app show something about updating, then checks that `id` says it, in the version's place, and that
/// everything is where it was `at_rest`.
fn in_the_versions_place(ui: &mut Ui<'_>, at_rest: &Places, id: &'static str, show: impl FnOnce(&mut App)) {
    ui.cx.update(show);

    assert!(ui.has(id), "{id} shows");
    assert!(!ui.has("version"), "{id} is in the version's place");
    assert_eq!(&Places::of(ui), at_rest, "everything is where it was while {id} shows");
}

/// As `Cmd-,` does. An assistive app finds it by its name, since it shows only a gear.
#[gpui_kit::test]
fn the_gear_opens_settings(cx: &mut TestAppContext) {
    let (_fake, mut ui) = on_a_fake_hub(cx);
    assert!(ui.shows_label("open-settings", "Settings"));

    ui.click("open-settings");

    ui.wait("Settings", |ui| ui.has("settings-back"));
}

/// As Check for Updates… in the menus does, here in a build that doesn't update, which says so.
#[gpui_kit::test]
fn check_for_updates_in_the_question_marks_menu_looks_now(cx: &mut TestAppContext) {
    let (_fake, mut ui) = on_a_fake_hub(cx);
    assert!(ui.shows_label("help", "Help"));
    assert!(!ui.has("update-answer"));

    ui.click("help");
    ui.click_menu_item("Check for Updates");

    assert!(ui.has("update-answer"));
}

/// Each merge to `main` is the next version, so its history is the changelog until there's a page of one.
#[gpui_kit::test]
fn changelog_in_the_question_marks_menu_opens_the_history_of_main(cx: &mut TestAppContext) {
    let (_fake, mut ui) = on_a_fake_hub(cx);

    ui.click("help");
    ui.click_menu_item("Changelog");

    assert_eq!(ui.cx.opened_url().as_deref(), Some("https://github.com/getroundhouse/roundhouse/commits/main"));
}

/// Opens a workspace with something typed in its chat, and an update downloaded.
fn typing_with_an_update_ready<'a>(cx: &'a mut TestAppContext, stack: &Stack, typed: &str) -> Ui<'a> {
    stack.client().repo_add(stack.repo().to_str().unwrap()).unwrap();
    let mut ui = Ui::open(cx, stack);
    ui.wait("the repository", |ui| ui.view().records().repos().len() == 1);
    ui.new_workspace();
    ui.input(typed);
    ui.cx.update(|cx| desktop::updates::show_ready("9.9.9", cx));
    ui
}

/// Starts a comment on the diff, then stops the hub, so what's typed in it can't reach the hub until this goes, and
/// restarting would lose it, and restarting gives up on it soon.
fn start_a_comment(ui: &mut Ui<'_>, stack: &Stack) -> Frozen {
    ui.give_up_on_a_frozen_hub_soon();
    let workspace = ui.view().selected().cloned().unwrap();
    std::fs::write(ui.worktree(&workspace).join("a.txt"), "one\ntwo\n").unwrap();
    let diff = ui.open_changes();
    ui.open_diff_of(&diff, "a.txt");
    ui.start_comment(&diff, "a.txt", 2);
    ui.view().drafts().flushed().recv().unwrap();
    let frozen = ui.freeze_hub(stack);
    ui.input("Why this word?");
    frozen
}

/// What the card asks before restarting to update, while it asks.
fn restart_question(ui: &Ui<'_>) -> Option<(&'static str, String)> {
    let question = ui.view().update_question.clone()?;
    assert!(matches!(question, UpdateQuestion::Restart { .. }));
    Some((question.title(), question.detail()))
}

/// Opens a fake-hub chat with `typed` in its composer and an update downloaded.
fn typing_with_an_update_ready_on_a_fake_hub<'a>(
    cx: &'a mut TestAppContext,
    typed: &str,
) -> (crate::support::FakeHub, Ui<'a>, client_core::fake_hub::Asked) {
    let (mut world, chat) = crate::support::one_chat(protocol::model::SessionStatus::Idle, Vec::new());
    let workspace = world.workspaces[0].id.clone();
    let patch = "diff --git a/a.txt b/a.txt\nindex 5626abf..814f4a4 100644\n--- a/a.txt\n+++ b/a.txt\n@@ -1 +1,2 @@\n one\n+two\n";
    world.diffs.insert(
        workspace,
        protocol::model::GitDiff {
            base_commit: protocol::model::CommitId::from("3f4c19c8a2d1e0b7f6a5c4d3e2f1a0b9c8d7e6f5"),
            patch: patch.to_string(),
            truncated: false,
        },
    );
    let asked = world.asked.clone();
    let (fake, mut ui) = crate::support::open_on_the_chat(cx, world, &chat);
    ui.input(typed);
    ui.cx.update(|cx| desktop::updates::show_ready("9.9.9", cx));
    (fake, ui, asked)
}

/// In the card, in place of its button, rather than in a dialog.
#[gpui_kit::test]
fn restarting_to_update_asks_first_when_something_would_be_lost(cx: &mut TestAppContext) {
    let (_fake, mut ui, _) = typing_with_an_update_ready_on_a_fake_hub(cx, "say:not sent yet");
    ui.view().drafts().flushed().recv().unwrap();
    ui.give_up_on_a_frozen_hub_soon();
    let diff = ui.open_changes();
    ui.open_diff_of(&diff, "a.txt");
    ui.start_comment(&diff, "a.txt", 2);
    // The fake hub answers `session_draft` so the composer text is kept, and leaves `workspace_comment_draft`
    // unanswered so the comment stays unsent.
    ui.input("Why this word?");

    ui.click("restart-to-update");

    ui.wait("the question", |ui| restart_question(ui).is_some());
    let (title, detail) = restart_question(&ui).unwrap();
    assert_eq!(title, "Restart to update?");
    assert_eq!(detail, "Something in 1 comment hasn't been sent, and restarting loses it.");
    assert!(ui.has("update-question"));
    assert!(!ui.has("restart-to-update"));
    assert!(ui.asked().is_none());
    ui.click("update-not-now");
    assert_eq!(restart_question(&ui), None);
    assert!(ui.has("restart-to-update"));
    assert!(!ui.has("update-problem"), "it didn't try to install");
    assert_eq!(ui.composer_text(), "say:not sent yet");
}

/// The hub keeps what's typed and attached in a composer, and restarting waits for it to get there, so restarting
/// loses none of it.
#[gpui_kit::test]
fn restarting_to_update_doesnt_ask_about_whats_typed_or_attached_in_a_composer(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = typing_with_an_update_ready(cx, &stack, "say:kept");
    ui.attach_a_file("build.log", "error at line 42\n");

    ui.click("restart-to-update");

    // Restarting goes ahead once the hub has answered what's typed and attached, which is on its way to it, waited for
    // on a thread of its own, so going ahead is waited for rather than looked for as soon as it's clicked.
    ui.wait("it to go ahead", |ui| ui.has("update-problem"));
    assert_eq!(restart_question(&ui), None);
}

/// What's typed and not yet kept, since typing hasn't paused, is on its way to the hub, so restarting waits for it
/// rather than asking.
#[gpui_kit::test]
fn restarting_to_update_waits_for_whats_on_its_way_to_the_hub(cx: &mut TestAppContext) {
    let (_fake, mut ui, asked) = typing_with_an_update_ready_on_a_fake_hub(cx, "say:kept");
    ui.view().drafts().flushed().recv().unwrap();
    // Once the hub has answered a change, the one after it waits for typing to pause. One letter, as typing several
    // can take longer than the pause in a test.
    ui.input("!");

    ui.click("restart-to-update");

    ui.wait("it to go ahead", |ui| ui.has("update-problem"));
    assert_eq!(restart_question(&ui), None);
    let sent = asked.last("session_draft").and_then(|v| v.get("draft")?.get("text")?.as_str().map(str::to_string));
    assert_eq!(sent.as_deref(), Some("say:kept!"));
}

/// The hub keeps a comment being written too, so restarting doesn't ask about one it has.
#[gpui_kit::test]
fn restarting_to_update_doesnt_ask_about_a_comment_the_hub_has(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = typing_with_an_update_ready(cx, &stack, "");
    let workspace = ui.view().selected().cloned().unwrap();
    std::fs::write(ui.worktree(&workspace).join("a.txt"), "one\ntwo\n").unwrap();
    let diff = ui.open_changes();
    ui.open_diff_of(&diff, "a.txt");
    ui.start_comment(&diff, "a.txt", 2);
    ui.input("Why this word?");

    ui.click("restart-to-update");

    ui.wait("it to go ahead", |ui| ui.has("update-problem"));
    assert_eq!(restart_question(&ui), None);
}

/// Opens the new-workspace dialog with an update downloaded.
fn the_dialog_with_an_update_ready<'a>(cx: &'a mut TestAppContext, stack: &Stack) -> Ui<'a> {
    let mut ui = Ui::open_with_a_repository(cx, stack);
    ui.cx.update(|cx| desktop::updates::show_ready("9.9.9", cx));
    ui.open_new_workspace();
    ui
}

/// What's left in the new-workspace dialog is for a first chat, and restarting would lose what the hub hasn't had of
/// it, as when the hub doesn't answer.
#[gpui_kit::test]
fn restarting_to_update_counts_what_the_hub_hasnt_had_of_the_new_workspace_dialog(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = the_dialog_with_an_update_ready(cx, &stack);
    ui.give_up_on_a_frozen_hub_soon();
    let _frozen = ui.freeze_hub(&stack);
    ui.input("half a thought");
    ui.press("escape");

    ui.click("restart-to-update");

    let (_, detail) = restart_question(&ui).unwrap();
    assert_eq!(detail, "Something in 1 chat hasn't been sent, and restarting loses it.");
}

#[gpui_kit::test]
fn restarting_to_update_doesnt_ask_about_whats_in_the_new_workspace_dialog_once_the_hub_has_it(
    cx: &mut TestAppContext,
) {
    let stack = Stack::new();
    let mut ui = the_dialog_with_an_update_ready(cx, &stack);
    ui.input("half a thought");
    ui.press("escape");

    ui.click("restart-to-update");

    ui.wait("it to go ahead", |ui| ui.has("update-problem"));
    assert_eq!(restart_question(&ui), None);
}

/// The card doesn't hold anything else up, so more can be typed while it asks, and it says so before losing it.
#[gpui_kit::test]
fn restarting_anyway_asks_again_when_more_would_be_lost_since_it_asked(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = typing_with_an_update_ready(cx, &stack, "say:not sent yet");
    let _frozen = start_a_comment(&mut ui, &stack);
    ui.click("restart-to-update");
    ui.open_new_workspace();
    ui.input("half a thought");
    ui.press("escape");

    ui.click("update-go-ahead");

    let (_, detail) = restart_question(&ui).unwrap();
    assert_eq!(detail, "Something in 1 chat and 1 comment hasn't been sent, and restarting loses it.");
    assert!(!ui.has("update-problem"), "it didn't try to install");
    // Only an app Velopack installed can install an update, so here it says it couldn't, which shows it went ahead.
    ui.click("update-go-ahead");
    assert_eq!(restart_question(&ui), None);
    assert!(ui.has("update-problem"));
}

/// Only an app Velopack installed can install an update, so here it says it couldn't, which shows it went ahead.
#[gpui_kit::test]
fn restarting_to_update_with_nothing_typed_asks_nothing(cx: &mut TestAppContext) {
    let (_fake, mut ui, _) = typing_with_an_update_ready_on_a_fake_hub(cx, "  ");
    assert!(!ui.has("update-problem"));

    ui.click("restart-to-update");

    // Restarting goes ahead once the hub has answered whatever's on its way to it, waited for on a thread of its own.
    ui.wait("it to go ahead", |ui| ui.has("update-problem"));
    assert_eq!(restart_question(&ui), None);
}

/// In the version's place, for a few seconds, rather than in an alert.
#[gpui_kit::test]
fn checking_for_updates_in_a_build_that_doesnt_update_says_so_in_the_sidebar(cx: &mut TestAppContext) {
    let (_fake, mut ui) = on_a_fake_hub(cx);
    assert!(!ui.has("update-answer"));

    choose(&mut ui, CHECK_FOR_UPDATES.0, CHECK_FOR_UPDATES.1);

    assert!(ui.has("update-answer"));
    assert!(ui.asked().is_none());
}

/// The sidebar already says why, which is the answer.
#[gpui_kit::test]
fn checking_for_updates_where_the_app_cant_update_adds_nothing_to_why(cx: &mut TestAppContext) {
    let (_fake, mut ui) = on_a_fake_hub(cx);
    let problem = Problem { kind: Kind::Translocated, detail: "/private/var/folders/AppTranslocation".to_string() };
    ui.cx.update(|cx| desktop::updates::show_problem(problem, cx));

    choose(&mut ui, CHECK_FOR_UPDATES.0, CHECK_FOR_UPDATES.1);

    assert!(ui.has("update-problem"));
    assert!(!ui.has("update-answer"));
    assert!(ui.asked().is_none());
}
