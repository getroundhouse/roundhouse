#![cfg(test)]

use std::time::Duration;

use desktop::app::Quitting;
use desktop::last_input::last_input_was;
use gpui_kit::{App, TestAppContext};
use protocol::client::ClientRequest;
use protocol::client::admin::ClientInUse;
use test_hub::{HeldList, rename_workspace};

use super::editing::{Editing, editing, numbered};
use crate::menus::{QUIT, choose};
use crate::support::wait_until;

fn editing_while_reporting_idle(cx: &mut TestAppContext) -> (Editing<'_>, HeldList) {
    cx.update(|cx| last_input_was(None, cx));
    let mut e = editing(cx, &numbered(3));
    let idle =
        e.hub.wire().hold(|request| matches!(request, ClientRequest::ClientInUse(ClientInUse { in_use: false })));
    e.ui.view().hub().set_in_use(false);
    e.ui.wait("the Idle report to reach the hub", |_| idle.held() == 1);
    e.type_at_the_end_of(2, "x");
    (e, idle)
}

#[gpui_kit::test]
fn quitting_waits_for_the_file_save_and_rename_with_an_activity_report_pending(cx: &mut TestAppContext) {
    let (mut e, idle) = editing_while_reporting_idle(cx);
    let save = e.hub.wire().hold(|request| matches!(request, ClientRequest::WorkspaceFilePatch(_)));
    let commands = e.ui.view().hub().commands();
    e.ui.allow_quit_to_finish();
    let rename = e.hub.wire().hold_next_seven_handler("Workspaces.rename");
    drop(e.ui.view().hub().send(rename_workspace(&e.showing, "Saved")));
    e.ui.wait("the rename to reach the hub", |_| rename.held() == 1);
    assert_eq!(e.saves(), 0);

    choose(&mut e.ui, QUIT.0, QUIT.1);
    e.ui.wait("the file save to reach the hub", |_| save.held() == 1);
    assert_eq!(e.ui.view().quitting, Quitting::Waiting);
    assert_eq!(e.saved(), numbered(3));
    let saved = commands.finished();
    assert!(saved.is_empty(), "Quit must wait for the file save");
    assert_eq!(e.asked.command_drains(), 1, "Quit deferred the cutoff until the file save finished");
    save.let_go();
    e.ui.wait("the file save to finish", |_| saved.try_recv().is_ok());
    e.ui.wait_for_quit_to_start();
    assert_eq!(rename.held(), 1);
    rename.let_go();

    e.ui.wait("quitting", |ui| ui.view().quitting == Quitting::Quit);
    assert_eq!(e.hub.workspace_record(&e.showing).title.as_deref(), Some("Saved"));
    assert_eq!(e.saved(), numbered(3).replace("line 2\n", "line 2x\n"));
    assert_eq!(idle.held(), 1);
    assert!(commands.finished().try_recv().is_ok(), "Quit reached its deadline waiting for activity");
    e.ui.cx.update(App::shutdown);
}

#[gpui_kit::test]
fn native_shutdown_waits_for_the_file_save_with_an_activity_report_pending(cx: &mut TestAppContext) {
    let (e, idle) = editing_while_reporting_idle(cx);
    let save = e.hub.wire().hold(|request| matches!(request, ClientRequest::WorkspaceFilePatch(_)));
    let commands = e.ui.view().hub().commands();
    // Shutdown holds the app thread. Release the save once the hub has it.
    let release = {
        let commands = commands.clone();
        std::thread::spawn(move || {
            wait_until("the file save to reach the hub", || save.held() == 1);
            assert!(commands.finished().try_recv().is_err(), "shutdown must wait for the file save");
            save.let_go();
        })
    };

    e.ui.cx.update(App::shutdown);

    assert_eq!(e.saved(), numbered(3).replace("line 2\n", "line 2x\n"));
    assert_eq!(idle.held(), 1);
    assert!(commands.finished().try_recv().is_ok(), "the native quit hook timed out waiting for activity");
    release.join().unwrap();
}

#[gpui_kit::test]
fn restart_progress_replaces_the_button_after_half_a_second_and_failure_brings_it_back(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(3));
    let save = e.hub.wire().hold(|request| matches!(request, ClientRequest::WorkspaceFilePatch(_)));
    e.type_at_the_end_of(2, "x");
    let ui = &mut e.ui;
    ui.cx.update(|cx| desktop::updates::show_ready("9.9.9", cx));
    let card = ui.bounds("update-card");
    let button = ui.bounds("restart-to-update");

    ui.click("restart-to-update");
    ui.wait("the file save to reach the hub", |_| save.held() == 1);
    ui.cx.executor().advance_clock(Duration::from_millis(499));
    assert_eq!(ui.label("restart-to-update").as_deref(), Some("Restart to update"));
    assert!(!ui.has("preparing-restart"));
    ui.click_at(button.center());
    ui.cx.executor().advance_clock(Duration::from_millis(1));

    assert!(!ui.has("restart-to-update"));
    assert_eq!(ui.label("preparing-restart").as_deref(), Some("Preparing to restart"));
    assert_eq!(ui.bounds("preparing-restart"), button);
    assert_eq!(ui.bounds("update-card"), card);
    assert!(ui.has("update-details"));

    save.let_go();
    ui.wait("the stand-in updater to fail", |ui| ui.has("update-problem"));
    assert!(!ui.has("preparing-restart"));
    assert_eq!(ui.label("restart-to-update").as_deref(), Some("Restart to update"));
}
