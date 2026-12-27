#![cfg(test)]

use std::time::Duration;

use desktop::app::UpdateQuestion;
use desktop::updates::{Download, Kind, Problem, show_download};
use gpui_kit::{App, AppContext as _, Bounds, Pixels, TestAppContext};
use protocol::client::ClientRequest;
use protocol::model::{CommitId, GitDiff, SessionStatus};
use test_hub::{Asked, TestHub};

use crate::menus::{CHECK_FOR_UPDATES, choose};
use crate::support::{Ui, one_chat, open_on_the_chat};

fn on_a_hub(cx: &mut TestAppContext) -> (TestHub, Ui<'_>) {
    let hub = TestHub::new();
    let ui = Ui::open_on(cx, &hub);
    (hub, ui)
}

#[gpui_kit::test]
fn a_downloaded_update_shows_as_a_card_over_the_version(cx: &mut TestAppContext) {
    let (_hub, mut ui) = on_a_hub(cx);
    assert!(ui.has("version"));
    assert!(!ui.has("update-card"));

    ui.cx.update(|cx| desktop::updates::show_ready("9.9.9", cx));

    assert!(ui.has("version"));
    assert!(ui.bounds("update-card").bottom() <= ui.bounds("build-line").top());
}

#[gpui_kit::test]
fn what_a_check_says_takes_the_versions_place_without_moving_the_sidebar(cx: &mut TestAppContext) {
    let (_hub, mut ui) = on_a_hub(cx);
    let at_rest = Places::of(&mut ui);
    for id in ["checking-for-updates", "update-answer", "update-problem"] {
        assert!(!ui.has(id), "{id} doesn't show before anything is said");
    }

    in_the_versions_place(&mut ui, &at_rest, "checking-for-updates", desktop::updates::show_checking);
    for (id, step) in [
        ("update-downloading", Download::UnknownSize),
        ("update-download", Download::Percent(0)),
        ("update-download", Download::Percent(100)),
        ("update-verifying", Download::Verifying),
    ] {
        in_the_versions_place(&mut ui, &at_rest, id, |cx| show_download(step, cx));
        assert!(!ui.has("update-card"));
    }
    in_the_versions_place(&mut ui, &at_rest, "update-answer", desktop::updates::show_up_to_date);
    in_the_versions_place(&mut ui, &at_rest, "update-problem", |cx| {
        let problem = Problem { kind: Kind::Translocated, detail: "/private/var/folders/AppTranslocation".to_string() };
        desktop::updates::show_problem(problem, cx);
    });
}

#[gpui_kit::test]
fn only_a_change_in_download_progress_animates_the_dots(cx: &mut TestAppContext) {
    let (_hub, mut ui) = on_a_hub(cx);
    let step = look::motion::PANEL;
    ui.cx.update(|cx| show_download(Download::Percent(0), cx));
    ui.settle(step);
    ui.cx.update(|cx| show_download(Download::Percent(12), cx));
    assert_eq!(ui.play(step), 0, "Reduce Motion goes straight to the new value");

    ui.allow_motion();
    ui.cx.update(|cx| show_download(Download::Percent(64), cx));
    assert!(ui.shows_label("update-download", "Downloading update"));
    assert!(ui.play(step / 2) > 0);
    assert!(ui.play(step / 2) > 0);
    assert_eq!(ui.play(step), 0, "a stalled download stops asking for frames");
}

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

fn in_the_versions_place(ui: &mut Ui<'_>, at_rest: &Places, id: &'static str, show: impl FnOnce(&mut App)) {
    ui.cx.update(show);

    assert!(ui.has(id), "{id} shows");
    assert!(!ui.has("version"), "{id} is in the version's place");
    assert_eq!(&Places::of(ui), at_rest, "everything is where it was while {id} shows");
}

/// An assistive app finds it by its name, since it shows only a gear.
#[gpui_kit::test]
fn the_gear_opens_settings(cx: &mut TestAppContext) {
    let (_hub, mut ui) = on_a_hub(cx);
    assert!(ui.shows_label("open-settings", "Settings"));

    ui.click("open-settings");

    ui.wait("Settings", |ui| ui.has("settings-back"));
}

#[gpui_kit::test]
fn check_for_updates_in_the_question_marks_menu_looks_now(cx: &mut TestAppContext) {
    let (_hub, mut ui) = on_a_hub(cx);
    assert!(ui.shows_label("help", "Help"));
    assert!(!ui.has("update-answer"));

    ui.click("help");
    ui.click_menu_item("Check for Updates");

    assert!(ui.has("update-answer"));
}

/// Each merge to `main` is the next version, so its history is the changelog until there's a page of one.
#[gpui_kit::test]
fn changelog_in_the_question_marks_menu_opens_the_history_of_main(cx: &mut TestAppContext) {
    let (_hub, mut ui) = on_a_hub(cx);

    ui.click("help");
    ui.click_menu_item("Changelog");

    assert_eq!(ui.cx.opened_url().as_deref(), Some("https://github.com/getroundhouse/roundhouse/commits/main"));
}

fn restart_question(ui: &Ui<'_>) -> Option<(&'static str, String)> {
    let question = ui.view().update_question.clone()?;
    assert!(matches!(question, UpdateQuestion::Restart { .. }));
    Some((question.title(), question.detail()))
}

fn typing_with_an_update_ready_on_a_hub<'a>(cx: &'a mut TestAppContext, typed: &str) -> (TestHub, Ui<'a>, Asked) {
    let (hub, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let workspace = hub.workspaces()[0].id.clone();
    let patch = "diff --git a/a.txt b/a.txt\nindex 5626abf..814f4a4 100644\n--- a/a.txt\n+++ b/a.txt\n@@ -1 +1,2 @@\n one\n+two\n";
    hub.set_diff(
        &workspace,
        GitDiff {
            base_commit: CommitId::from("3f4c19c8a2d1e0b7f6a5c4d3e2f1a0b9c8d7e6f5"),
            patch: patch.to_string(),
            truncated: false,
        },
    );
    let asked = hub.asked();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.input(typed);
    ui.cx.update(|cx| desktop::updates::show_ready("9.9.9", cx));
    (hub, ui, asked)
}

#[gpui_kit::test]
fn restarting_to_update_asks_first_when_something_would_be_lost(cx: &mut TestAppContext) {
    let (hub, mut ui, _) = typing_with_an_update_ready_on_a_hub(cx, "say:not sent yet");
    ui.view().drafts().flushed().recv().unwrap();
    ui.give_up_on_a_frozen_hub_soon();
    let diff = ui.open_changes();
    ui.open_diff_of(&diff, "a.txt");
    hub.wire().hold_forever(|r| matches!(r, ClientRequest::WorkspaceCommentDraft(_)));
    ui.start_comment(&diff, "a.txt", 2);
    // The hub answers `session_draft` so the composer text is kept, and `workspace_comment_draft` is held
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

#[gpui_kit::test]
fn restarting_to_update_doesnt_ask_about_whats_typed_or_attached_in_a_composer(cx: &mut TestAppContext) {
    let (_hub, mut ui, _) = typing_with_an_update_ready_on_a_hub(cx, "say:kept");
    ui.attach_a_file("build.log", "error at line 42\n");

    ui.click("restart-to-update");

    // Restarting goes ahead once the hub has answered what's typed and attached, which is on its way to it, waited for
    // on a separate thread, so going ahead is waited for rather than looked for as soon as it's clicked.
    ui.wait("it to go ahead", |ui| ui.has("update-problem"));
    assert_eq!(restart_question(&ui), None);
}

#[gpui_kit::test]
fn restarting_to_update_waits_for_whats_on_its_way_to_the_hub(cx: &mut TestAppContext) {
    let (_hub, mut ui, asked) = typing_with_an_update_ready_on_a_hub(cx, "say:kept");
    ui.view().drafts().flushed().recv().unwrap();
    // One letter, as typing several can take longer than the pause in a test.
    ui.input("!");

    ui.click("restart-to-update");

    ui.wait("it to go ahead", |ui| ui.has("update-problem"));
    assert_eq!(restart_question(&ui), None);
    let sent = asked.last("session_draft").and_then(|v| v.get("draft")?.get("text")?.as_str().map(str::to_string));
    assert_eq!(sent.as_deref(), Some("say:kept!"));
}

#[gpui_kit::test]
fn restarting_to_update_doesnt_ask_about_a_comment_the_hub_has(cx: &mut TestAppContext) {
    let (_hub, mut ui, _) = typing_with_an_update_ready_on_a_hub(cx, "");
    let diff = ui.open_changes();
    ui.open_diff_of(&diff, "a.txt");
    ui.start_comment(&diff, "a.txt", 2);
    ui.input("Why this word?");

    ui.click("restart-to-update");

    ui.wait("it to go ahead", |ui| ui.has("update-problem"));
    assert_eq!(restart_question(&ui), None);
}

fn the_dialog_with_an_update_ready(cx: &mut TestAppContext) -> (TestHub, Ui<'_>) {
    let hub = TestHub::new();
    hub.project("signals");
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the repository", |ui| ui.view().records().projects().len() == 1);
    ui.cx.update(|cx| desktop::updates::show_ready("9.9.9", cx));
    ui.open_new_workspace();
    (hub, ui)
}

#[gpui_kit::test]
fn restarting_to_update_counts_what_the_hub_hasnt_had_of_the_new_workspace_dialog(cx: &mut TestAppContext) {
    let (hub, mut ui) = the_dialog_with_an_update_ready(cx);
    ui.give_up_on_a_frozen_hub_soon();
    hub.wire().hold_forever(|r| matches!(r, ClientRequest::NewWorkspaceDraftKeep(_)));
    ui.input("half a thought");
    ui.press("escape");

    ui.click("restart-to-update");

    ui.wait("the question", |ui| restart_question(ui).is_some());
    let (_, detail) = restart_question(&ui).unwrap();
    assert_eq!(detail, "Something in 1 chat hasn't been sent, and restarting loses it.");
}

#[gpui_kit::test]
fn restarting_to_update_doesnt_ask_about_whats_in_the_new_workspace_dialog_once_the_hub_has_it(
    cx: &mut TestAppContext,
) {
    let (_hub, mut ui) = the_dialog_with_an_update_ready(cx);
    ui.input("half a thought");
    ui.press("escape");

    ui.click("restart-to-update");

    ui.wait("it to go ahead", |ui| ui.has("update-problem"));
    assert_eq!(restart_question(&ui), None);
}

#[gpui_kit::test]
fn restarting_anyway_asks_again_when_more_would_be_lost_since_it_asked(cx: &mut TestAppContext) {
    let (hub, mut ui, _) = typing_with_an_update_ready_on_a_hub(cx, "say:not sent yet");
    ui.view().drafts().flushed().recv().unwrap();
    ui.give_up_on_a_frozen_hub_soon();
    let diff = ui.open_changes();
    ui.open_diff_of(&diff, "a.txt");
    ui.start_comment(&diff, "a.txt", 2);
    ui.view().drafts().flushed().recv().unwrap();
    hub.wire().hold_forever(|r| {
        matches!(r, ClientRequest::WorkspaceCommentDraft(_) | ClientRequest::NewWorkspaceDraftKeep(_))
    });
    ui.input("Why this word?");
    ui.click("restart-to-update");
    ui.wait("the question", |ui| restart_question(ui).is_some());
    ui.open_new_workspace();
    ui.input("half a thought");
    ui.press("escape");

    ui.click("update-go-ahead");

    ui.wait("the updated question", |ui| {
        restart_question(ui).is_some_and(|(_, detail)| detail.contains("1 chat and 1 comment"))
    });
    let (_, detail) = restart_question(&ui).unwrap();
    assert_eq!(detail, "Something in 1 chat and 1 comment hasn't been sent, and restarting loses it.");
    assert!(!ui.has("update-problem"), "it didn't try to install");
    // Only an app Velopack installed can install an update, so here it says it couldn't, which shows it went ahead.
    ui.click("update-go-ahead");
    ui.wait("it to go ahead", |ui| ui.has("update-problem"));
    assert_eq!(restart_question(&ui), None);
}

#[gpui_kit::test]
fn restarting_to_update_with_nothing_typed_asks_nothing(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;

    let (_hub, mut ui, _) = typing_with_an_update_ready_on_a_hub(cx, "  ");
    assert!(!ui.has("update-problem"));

    ui.click_and_leave("restart-to-update");
    // Draw the first frame before the stand-in updater can fail.
    ui.redraw();
    ui.cx
        .update_window(ui.handle, |_, window, _| {
            assert_eq!(window.find("restart-to-update").label(), Some("Restart to update"));
            assert!(window.try_find("preparing-restart").is_none());
        })
        .unwrap();

    ui.wait("it to go ahead", |ui| ui.has("update-problem"));
    assert_eq!(restart_question(&ui), None);
    ui.cx.executor().advance_clock(Duration::from_millis(500));
    assert!(!ui.has("preparing-restart"));
    assert!(ui.on("restart-to-update"));
}

#[gpui_kit::test]
fn checking_for_updates_in_a_build_that_doesnt_update_says_so_in_the_sidebar(cx: &mut TestAppContext) {
    let (_hub, mut ui) = on_a_hub(cx);
    assert!(!ui.has("update-answer"));

    choose(&mut ui, CHECK_FOR_UPDATES.0, CHECK_FOR_UPDATES.1);

    assert!(ui.has("update-answer"));
    assert!(ui.asked().is_none());
}

#[gpui_kit::test]
fn checking_for_updates_where_the_app_cant_update_adds_nothing_to_why(cx: &mut TestAppContext) {
    let (_hub, mut ui) = on_a_hub(cx);
    let problem = Problem { kind: Kind::Translocated, detail: "/private/var/folders/AppTranslocation".to_string() };
    ui.cx.update(|cx| desktop::updates::show_problem(problem, cx));

    choose(&mut ui, CHECK_FOR_UPDATES.0, CHECK_FOR_UPDATES.1);

    assert!(ui.has("update-problem"));
    assert!(!ui.has("update-answer"));
    assert!(ui.asked().is_none());
}

#[gpui_kit::test]
fn restart_progress_and_a_draft_warning_share_the_version_recovery_screen(cx: &mut TestAppContext) {
    use desktop::app::{ConnectionFailure, PairedHub};
    use gpui_kit::test::TestWindowExt as _;

    let (hub, mut ui, _) = typing_with_an_update_ready_on_a_hub(cx, "");
    let studio =
        PairedHub { hub_name: "Studio".into(), hub_key: "ab".repeat(32).into(), relay: None, direct: Vec::new() };
    let failure =
        ConnectionFailure::RemoteProtocolBreak(client_core::OlderSide::Client { hub_version: "9.9.9".into() });
    ui.give_up_on_a_frozen_hub_soon();
    hub.wire().hold_forever(|request| matches!(request, ClientRequest::SessionDraft(_)));
    ui.input("unsaved");
    let view = ui.view.clone();
    ui.cx.update(|cx| view.update(cx, |view, cx| view.show_failed(Some(studio), failure, cx)));
    ui.wait("the recovery action", |ui| ui.has("failed-restart-to-update"));
    assert!(!ui.has("toggle-sidebar"));
    ui.click_and_leave("failed-restart-to-update");
    ui.redraw();
    ui.cx
        .update_window(ui.handle, |_, window, _| {
            assert_eq!(window.find("failed-restart-to-update").label(), Some("Restart to update"));
        })
        .unwrap();
    ui.wait("confirmation before losing the draft", |ui| ui.has("update-not-now"));
    assert!(!ui.has("toggle-sidebar"));
    assert!(ui.has("update-go-ahead"));
    ui.click("update-not-now");
    assert!(ui.on("failed-restart-to-update"));
    assert_eq!(ui.composer_text(), "unsaved");
}

#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn opening_login_items_cancels_the_restart_until_chosen_again(cx: &mut TestAppContext) {
    use desktop::{Permission, Standing};
    let (_hub, mut ui, _) = typing_with_an_update_ready_on_a_hub(cx, "say:kept");
    ui.cx.update(|cx| desktop::set_permission(Permission::Background, Standing::Off, cx));
    ui.click("restart-to-update");
    ui.wait("the warning", |ui| ui.has("login-items"));
    assert_eq!(ui.asked().unwrap().0, "Restart to update?");
    assert!(!ui.has("quit-stop-hub"));
    ui.click("login-items");
    assert_eq!(ui.cx.read(desktop::permissions_opened), [Permission::Background]);
    assert!(ui.cx.read(desktop::shutdown_deadline).is_none());
    assert!(ui.has("restart-to-update"));
    ui.click("restart-to-update");
    ui.wait("the warning again", |ui| ui.has("login-items"));
    ui.click("quit-act");
    ui.wait("the test updater to try installing", |ui| ui.has("update-problem"));
}
