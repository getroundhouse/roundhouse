#![cfg(test)]

use desktop::app::Quitting;
use desktop::last_input::last_input_was;
use gpui_kit::{App, TestAppContext};
use protocol::client::ClientRequest;
use protocol::client::admin::ClientInUse;
use test_hub::HeldList;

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
fn quitting_waits_for_the_file_save_with_an_activity_report_pending(cx: &mut TestAppContext) {
    let (mut e, idle) = editing_while_reporting_idle(cx);
    let save = e.hub.wire().hold(|request| matches!(request, ClientRequest::WorkspaceFilePatch(_)));
    let commands = e.ui.view().hub().commands();

    choose(&mut e.ui, QUIT.0, QUIT.1);
    e.ui.wait("the file save to reach the hub", |_| save.held() == 1);
    assert_eq!(e.ui.view().quitting, Quitting::Waiting);
    assert_eq!(e.saved(), numbered(3));
    assert!(commands.finished().try_recv().is_err(), "Quit must wait for the file save");
    save.let_go();

    e.ui.wait("quitting", |ui| ui.view().quitting == Quitting::Quit);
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
