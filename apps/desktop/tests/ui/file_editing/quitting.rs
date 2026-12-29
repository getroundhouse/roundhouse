#![cfg(test)]

use std::time::Duration;

use client_core::Hub;
use client_core::unsaved_edit::{Step, UnsavedEdit};
use desktop::app::Quitting;
use desktop::last_input::last_input_was;
use gpui_kit::{App, TestAppContext};
use protocol::client::ClientRequest;
use protocol::client::admin::ClientInUse;
use test_hub::{HeldList, TestHub, WorktreeTexts, rename_workspace};

use super::editing::{Editing, PATH, editing, numbered, says};
use crate::all_files::viewer;
use crate::menus::{QUIT, choose};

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
    assert!(commands.finished().try_recv().is_ok(), "file saves must bypass the legacy counter");
    assert_eq!(e.asked.command_drains(), 1, "Quit deferred the cutoff until the file save finished");
    e.ui.wait_for_quit_to_start();
    save.let_go();
    e.ui.wait("the file save to finish", |ui| says(ui).is_none());
    assert_eq!(e.ui.view().quitting, Quitting::Waiting);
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
fn stalled_saves_leave_room_for_another_hub_and_a_reconnect_during_quit(cx: &mut TestAppContext) {
    let mut e = editing(cx, "one");
    e.type_at_the_end_of(1, "!");
    e.ui.allow_quit_to_finish();
    let tasks = e.ui.cx.read(desktop::app_tasks).unwrap();
    let slow = TestHub::new();
    let id = slow.workspace(&slow.project("repo"), "slow");
    let texts = WorktreeTexts::default();
    slow.set_worktree_texts(texts.clone());
    let held = slow.wire().hold(|r| matches!(r, ClientRequest::WorkspaceFilePatch(p) if p.path.as_str() != PATH));
    let hub = Hub::caught_up_on(&slow.connect("desktop").unwrap());
    let save = |path: &str| {
        texts.write(path, "old");
        let mut edit = UnsavedEdit::new("old");
        drop(edit.typed("new"));
        let Some(Step::Save(job)) = edit.finish().into_iter().next() else { panic!("expected a save") };
        drop(edit.submit(job, &tasks, &hub, id.clone(), path.into()).unwrap());
    };
    for n in 0..8 {
        save(&format!("{n}.txt"));
    }
    e.ui.wait("four blocking saves", |_| held.held() >= 4);

    choose(&mut e.ui, QUIT.0, QUIT.1);
    e.ui.wait_for_quit_to_start();
    hub.carry_on_to(&slow.connect("desktop").unwrap());
    save(PATH);
    e.wait_for_the_save("the healthy hub", "one!");
    e.ui.wait("the replacement connection", |_| texts.text(PATH).as_deref() == Some("new"));
    assert_eq!(held.held(), 4);
    assert_eq!(e.ui.view().quitting, Quitting::Waiting);
    held.let_go();
    e.ui.wait("all queued saves", |ui| ui.view().quitting == Quitting::Quit);
    for n in 0..8 {
        assert_eq!(texts.text(&format!("{n}.txt")).as_deref(), Some("new"));
    }
}

#[gpui_kit::test]
fn native_quit_saves_even_when_the_view_closes_before_first_poll(cx: &mut TestAppContext) {
    let clock = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
    let (Editing { hub, mut ui, texts, asked, .. }, idle) = editing_while_reporting_idle(cx);
    ui.cx.update(|cx| desktop::use_app_runtime(clock.handle().clone(), cx));
    ui.allow_quit_to_finish();
    let tasks = ui.cx.read(desktop::app_tasks).unwrap();
    let editor = viewer(&ui).downgrade();
    let save = hub.wire().hold(|r| matches!(r, ClientRequest::WorkspaceFilePatch(_)));

    let wait = ui.cx.update(desktop::app::native_quit);
    assert_eq!(asked.count("workspace_file_patch"), 0);
    assert!(ui.view().hub().commands().finished().try_recv().is_ok());
    drop(ui);
    cx.update(|_| {});
    assert!(editor.upgrade().is_none());

    clock.block_on(async {
        let mut wait = std::pin::pin!(wait);
        tokio::select! {
            () = &mut wait => panic!("Quit missed the save"),
            () = waiting::task::wait("waiting for the file save", || tasks.wait_started() && save.held() == 1) => {}
        }
        assert!(!tasks.is_empty());
        save.let_go();
        waiting::task::for_signal("native Quit", wait).await;
    });
    assert_eq!(texts.text(PATH).unwrap(), numbered(3).replace("line 2\n", "line 2x\n"));
    assert_eq!(idle.held(), 1);
}

#[gpui_kit::test]
fn keep_working_leaves_the_same_save_for_the_next_quit(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(3));
    let save = e.hub.wire().hold(|r| matches!(r, ClientRequest::WorkspaceFilePatch(_)));
    e.type_at_the_end_of(1, "a");
    e.ui.press("secondary-s");
    e.ui.wait("the first save at the hub", |_| save.held() == 1);
    e.type_at_the_end_of(2, "b");
    let draft = e.ui.leave_unsent_draft(&e.hub);
    choose(&mut e.ui, QUIT.0, QUIT.1);
    e.ui.wait("the question", |ui| ui.asked().is_some());
    let expired = e.ui.cx.read(desktop::shutdown_deadline).unwrap();
    let tasks = e.ui.cx.read(desktop::app_tasks).unwrap();
    assert!(!tasks.is_empty());
    assert_eq!(tasks.submit(async { 7 }).blocking_recv(), Ok(7));

    e.ui.press("enter");
    assert_eq!(e.ui.view().quitting, Quitting::No);
    assert_eq!(e.ui.cx.read(desktop::shutdown_deadline), None);
    draft.let_go();
    let flushed = e.ui.view().hub().drafts().flushed();
    e.ui.wait("the draft to finish flushing", |_| flushed.try_recv().is_ok());

    e.ui.allow_quit_to_finish();
    choose(&mut e.ui, QUIT.0, QUIT.1);
    e.ui.wait_for_quit_to_start();
    assert!(e.ui.cx.read(desktop::shutdown_deadline).unwrap() > expired);
    assert_eq!(e.saves(), 1);
    assert_eq!(e.saved(), numbered(3));
    save.let_go();
    e.ui.wait("quitting after both saves", |ui| ui.view().quitting == Quitting::Quit);
    assert_eq!(e.saved(), "line 1a\nline 2b\nline 3\n");
    assert_eq!(e.saves(), 2);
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
    assert_eq!(e.saved(), numbered(3).replace("line 2\n", "line 2x\n"));
}
