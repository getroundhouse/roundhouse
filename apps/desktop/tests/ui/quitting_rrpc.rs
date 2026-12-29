#![cfg(test)]

use desktop::app::Quitting;
use gpui_kit::{App, TestAppContext};
use protocol::client::titles::RenameOutcome;
use protocol::model::{SessionStatus, WorkspaceId, WorktreeFiles};
use test_hub::{HeldList, TestHub, rename_workspace};

use crate::menus::{QUIT, choose};
use crate::support::{ClientDir, Ui, direct_source, wait_until};

fn open_with_control(cx: &mut TestAppContext) -> (ClientDir, TestHub, WorkspaceId, Ui<'_>) {
    cx.update(|cx| desktop::last_input::last_input_was(None, cx));
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let (dir, source) = direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source.with_direct(hub.connector_with_seven_control()));
    ui.allow_quit_to_finish();
    (dir, hub, workspace, ui)
}

fn hold_activity(hub: &TestHub, in_use: bool, ui: &mut Ui<'_>) -> (HeldList, client_core::Reply<()>) {
    let activity = hub.wire().hold_next_seven_handler("Connection.set_activity");
    let reply = ui.view().hub().report_in_use(in_use).unwrap();
    ui.wait("the rRPC activity report to reach the hub", |_| activity.held() == 1);
    assert_eq!(hub.asked().count("client_in_use"), 0, "activity must take the rRPC path");
    assert!(hub.asked().count("Connection.set_activity") >= 1);
    (activity, reply)
}

fn start_dropped_rename(hub: &TestHub, workspace: &WorkspaceId, title: &str, ui: &mut Ui<'_>) -> HeldList {
    let rename = hub.wire().hold_next_seven_handler("Workspaces.rename");
    drop(ui.view().hub().send(rename_workspace(workspace, title)));
    ui.wait("the rename to reach the hub handler", |_| rename.held() == 1);
    assert!(ui.view().hub().commands().finished().try_recv().is_ok(), "legacy counter must not cover rRPC rename");
    rename
}

fn quit_during_save(hub: &TestHub, ui: &mut Ui<'_>) {
    choose(ui, QUIT.0, QUIT.1);
    assert_eq!(hub.asked().command_drains(), 1);
    ui.wait_for_quit_to_start();
    assert!(!ui.cx.read(desktop::app_tasks).unwrap().is_empty());
}

#[gpui_kit::test]
fn activity_reports_alone_do_not_hold_quit_open(idle: &mut TestAppContext, in_use: &mut TestAppContext) {
    for (cx, active) in [(idle, false), (in_use, true)] {
        let (_dir, hub, _, mut ui) = open_with_control(cx);
        if active {
            ui.view().hub().report_in_use(false).unwrap().wait().unwrap();
        }
        let (activity, reply) = hold_activity(&hub, active, &mut ui);

        choose(&mut ui, QUIT.0, QUIT.1);
        ui.wait("quitting", |ui| ui.view().quitting == Quitting::Quit);

        assert_eq!(hub.asked().command_drains(), 1);
        assert_eq!(activity.held(), 1);
        activity.let_go();
        reply.wait().expect("the activity call must still be live when Quit finishes");
    }
}

#[gpui_kit::test]
fn quit_waits_for_dropped_rename_and_ignores_pending_activity_and_later_admissions(cx: &mut TestAppContext) {
    let (_dir, hub, workspace, mut ui) = open_with_control(cx);
    let (activity, _) = hold_activity(&hub, false, &mut ui);
    let first = start_dropped_rename(&hub, &workspace, "First", &mut ui);

    quit_during_save(&hub, &mut ui);
    let second = hub.wire().hold_next_seven_handler("Workspaces.rename");
    let later = ui.view().hub().send(rename_workspace(&workspace, "Second"));
    ui.wait("the later rename to reach the hub", |_| second.held() == 1);
    assert_eq!(hub.workspace_record(&workspace).title, None);
    first.let_go();
    ui.wait("quitting", |ui| ui.view().quitting == Quitting::Quit);
    assert_eq!(hub.workspace_record(&workspace).title.as_deref(), Some("First"));

    ui.cx.update(App::shutdown);
    assert_eq!(hub.asked().command_drains(), 1, "native shutdown took a second cutoff");
    assert_eq!(activity.held(), 1);
    assert_eq!(second.held(), 1);
    assert_eq!(hub.workspace_record(&workspace).title.as_deref(), Some("First"));
    second.let_go();
    activity.let_go();
    assert_eq!(later.wait(), Ok(RenameOutcome::Renamed), "the later command must still be live when Quit finishes");
}

#[gpui_kit::test]
fn native_shutdown_and_window_close_wait_for_dropped_rename_despite_pending_activity(
    native: &mut TestAppContext,
    closing: &mut TestAppContext,
) {
    let (_dir, hub, workspace, mut ui) = open_with_control(native);
    let (activity, _) = hold_activity(&hub, false, &mut ui);
    let rename = start_dropped_rename(&hub, &workspace, "Native", &mut ui);
    let weak = ui.view.downgrade();

    let wait = ui.start_native_quit();
    assert_eq!(hub.asked().command_drains(), 1);
    drop(ui);
    assert!(native.read(|_| weak.upgrade().is_none()));
    assert_eq!(hub.workspace_record(&workspace).title, None);
    rename.let_go();
    native.foreground_executor().block_test(wait);

    assert_eq!(activity.held(), 1);
    assert_eq!(hub.workspace_record(&workspace).title.as_deref(), Some("Native"));
    activity.let_go();

    let (_dir, hub, workspace, mut ui) = open_with_control(closing);
    let (activity, _) = hold_activity(&hub, false, &mut ui);
    let rename = start_dropped_rename(&hub, &workspace, "Closed", &mut ui);
    let weak = ui.view.downgrade();
    let tasks = ui.cx.read(desktop::app_tasks).unwrap();
    ui.close_window_to_quit();
    drop(ui);

    assert!(closing.read(|_| weak.upgrade().is_none()), "window removal must drop the last AppView");
    assert_eq!(hub.asked().command_drains(), 1);
    wait_until("window close to wait for the app's tasks", || {
        closing.run_until_parked();
        tasks.wait_started()
    });
    assert!(!tasks.is_empty());
    assert_eq!(closing.read(crate::support::quits), 0);
    assert_eq!(hub.workspace_record(&workspace).title, None);
    rename.let_go();
    wait_until("quitting after window close", || {
        closing.run_until_parked();
        closing.read(crate::support::quits) == 1
    });

    assert_eq!(activity.held(), 1);
    assert_eq!(hub.workspace_record(&workspace).title.as_deref(), Some("Closed"));
    activity.let_go();
}

#[gpui_kit::test]
fn quit_disconnect_unblocks_rename_and_reconnect_never_replays(cx: &mut TestAppContext) {
    let (_dir, hub, workspace, mut ui) = open_with_control(cx);
    let linked = ui.view().hub().clone();
    let connection = linked.connection_round().1.unwrap();
    let rename = start_dropped_rename(&hub, &workspace, "Lost", &mut ui);
    quit_during_save(&hub, &mut ui);

    connection.application_failed()(rrpc::Error::Disconnected.into());
    ui.wait("quitting after disconnect", |ui| ui.view().quitting == Quitting::Quit);
    let next = hub.connector_with_seven_control()(&"desktop".into()).unwrap();
    let round = linked.round();
    linked.carry_on_to(&next);

    assert_ne!(linked.round(), round);
    assert_eq!(hub.asked().count("Workspaces.rename"), 1, "reconnect replayed the rename");
    assert_eq!(rename.held(), 1, "losing the caller stopped a rename the hub had started");
    rename.let_go();
}

#[gpui_kit::test]
fn quit_timeout_keeps_rename_alive_and_keep_working_gets_a_fresh_deadline(cx: &mut TestAppContext) {
    let (_dir, hub, workspace, mut ui) = open_with_control(cx);
    let draft = ui.leave_unsent_draft(&hub);

    hub.worker(&workspace).set_worktree(WorktreeFiles { paths: vec!["new.txt".into()], ..Default::default() });
    ui.click("sidebar-tab-all-files");
    ui.wait("All files to refresh while the draft is unsent", |ui| ui.has("all-file-new.txt"));
    assert_eq!(draft.held(), 1);

    let first = start_dropped_rename(&hub, &workspace, "Kept", &mut ui);

    choose(&mut ui, QUIT.0, QUIT.1);
    ui.wait("the question", |ui| ui.asked().is_some());
    let expired = ui.cx.read(desktop::shutdown_deadline).expect("active deadline while asking");
    assert_eq!(first.held(), 1, "timing out Quit aborted the rRPC rename");

    ui.press("enter");
    assert!(ui.asked().is_none());
    assert_eq!(ui.view().quitting, Quitting::No);
    assert_eq!(ui.cx.read(desktop::shutdown_deadline), None);
    first.let_go();
    wait_until("the first rename to commit", || hub.workspace_record(&workspace).title.as_deref() == Some("Kept"));
    draft.let_go();
    let flushed = ui.view().hub().drafts().flushed();
    ui.wait("the unsent draft to finish flushing", |_| flushed.try_recv().is_ok());

    ui.allow_quit_to_finish();
    let second = start_dropped_rename(&hub, &workspace, "Second", &mut ui);
    quit_during_save(&hub, &mut ui);
    let next = ui.cx.read(desktop::shutdown_deadline).expect("fresh deadline");
    assert!(next > expired, "cancelled Quit reused an expired deadline");
    second.let_go();
    ui.wait("quitting after the fresh cutoff", |ui| ui.view().quitting == Quitting::Quit);
    assert_eq!(hub.workspace_record(&workspace).title.as_deref(), Some("Second"));
}

#[gpui_kit::test]
fn quit_waits_for_the_settings_switch_after_its_panel_closes(cx: &mut TestAppContext) {
    const SWITCH: &str = "Keep computer awake while agents are working";
    let (_dir, hub, _, mut ui) = open_with_control(cx);
    crate::settings::open_settings(&mut ui);
    ui.click("settings-page-hub-general");
    ui.wait("the hub switch", |ui| ui.labelled(SWITCH).first().is_some_and(|s| s.disabled() != Some(true)));
    let before = hub.hub_settings().keep_awake;
    let save = hub.wire().hold_next_seven_handler("HubSwitches.set");
    ui.click_label(SWITCH);
    ui.wait("the switch to reach the hub", |_| save.held() == 1);
    ui.press("escape");
    ui.wait("Settings to close", |ui| !ui.has("settings-page-hub-general"));
    quit_during_save(&hub, &mut ui);
    assert_eq!(hub.hub_settings().keep_awake, before);
    save.let_go();
    ui.wait("quitting after the save", |ui| ui.view().quitting == Quitting::Quit);
    assert_ne!(hub.hub_settings().keep_awake, before);
    assert_eq!(hub.asked().count("HubSwitches.set"), 1);
}
