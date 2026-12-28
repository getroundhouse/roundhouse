use std::time::Duration;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, ElementId, TestAppContext, px, size};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{WorkspaceId, WorkspaceStatus};
use protocol::worker::WorkerRequest;
use test_hub::{TestHub, WorkerAnswer};

use crate::support::{Ui, sidebar_row, with_a_chat};

fn warning(id: &WorkspaceId) -> ElementId {
    ElementId::Name(format!("archive-warning-{id}").into())
}

fn toast(id: &WorkspaceId) -> ElementId {
    ElementId::Name(format!("archive-toast-{id}").into())
}

fn refuse(hub: &TestHub) {
    hub.on_worker_request(|request| {
        matches!(request, WorkerRequest::RemoveWorkspace(_))
            .then(|| WorkerAnswer::Now(Err(ApiError::new(ErrorCode::Worker, "the folder is in use"))))
    });
}

fn fail(ui: &mut Ui, id: &WorkspaceId) {
    ui.hover(sidebar_row(id));
    ui.click(ElementId::Name(format!("archive-{id}").into()));
    ui.wait("the workspace warning", |ui| ui.is_free() && ui.has(warning(id)));
    assert!(ui.has(toast(id)));
    assert!(ui.view().error.is_none());
}

#[gpui_kit::test]
fn closing_the_toast_keeps_the_warning_and_retry_checks_the_workspace_again(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let repo = hub.project("signals");
    let [going, showing] = ["alder", "aspen"].map(|name| with_a_chat(&hub, &repo, name));
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the chat", |ui| ui.view().selected() == Some(&showing) && ui.has("send"));
    ui.input("a draft");
    refuse(&hub);
    fail(&mut ui, &going);
    ui.input(" in progress");
    assert_eq!(ui.composer_text(), "a draft in progress");
    ui.click_label("Dismiss notice. Couldn’t archive alder.");
    assert!(!ui.has(toast(&going)));
    ui.click(warning(&going));
    assert!(ui.has("retry"));
    assert!(ui.shows_label("archive-reason", "The folder is in use."));
    assert_eq!(ui.view().selected(), Some(&showing));
    hub.on_worker_request(|_| None);
    ui.click("retry");
    ui.wait("archive to finish", |ui| {
        ui.is_free() && ui.view().records().workspace(&going).unwrap().status == WorkspaceStatus::Archived
    });
    assert_eq!(hub.asked().count("Workspaces.archive"), 2);
    assert!(!ui.has(warning(&going)));
    assert!(!ui.has("retry"));
    assert_eq!(ui.view().selected(), Some(&showing));
}

#[gpui_kit::test]
fn a_toast_leaves_send_clear_and_pauses_while_the_pointer_is_over_it(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let repo = hub.project("signals");
    let [first, second, showing] = ["alder", "birch", "aspen"].map(|name| with_a_chat(&hub, &repo, name));
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the chat", |ui| ui.view().selected() == Some(&showing) && ui.has("send"));
    refuse(&hub);
    fail(&mut ui, &first);
    fail(&mut ui, &second);
    ui.cx.update_window(ui.handle, |_, window, _| window.resize(size(px(928.0), px(860.0)))).unwrap();
    let lower = ui.bounds(toast(&first));
    let upper = ui.bounds(toast(&second));
    assert!(upper.bottom() < lower.top());
    assert!(!lower.intersects(&ui.bounds("send")));
    ui.cx.executor().advance_clock(Duration::from_secs(3));
    ui.hover(toast(&first));
    ui.cx.executor().advance_clock(Duration::from_secs(7));
    assert!(ui.has(toast(&first)));
    assert!(!ui.has(toast(&second)));
    ui.hover("send");
    ui.cx.executor().advance_clock(Duration::from_secs(2));
    assert!(ui.has(toast(&first)), "leaving the toast resumes its remaining time");
    ui.cx.executor().advance_clock(Duration::from_secs(2));
    assert!(!ui.has(toast(&first)), "hovering did not restart the full six seconds");
    ui.click(warning(&first));
    ui.click_label("Dismiss");
    assert!(!ui.has(warning(&first)));
    assert!(ui.has(warning(&second)));
    assert_eq!(hub.asked().count("Workspaces.archive"), 2);
}

fn tab_to(ui: &mut Ui<'_>, id: &ElementId) {
    ui.bring_to_front();
    for _ in 0..80 {
        ui.press("tab");
        if ui.cx.update_window(ui.handle, |_, window, _| window.try_find(id.clone()).and_then(|e| e.focused())).unwrap()
            == Some(true)
        {
            return;
        }
    }
    panic!("{id:?} was never reached by Tab");
}

#[gpui_kit::test]
fn keyboard_focus_keeps_the_toast_and_opens_the_warning_without_switching_chats(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let repo = hub.project("signals");
    let [going, showing] = ["alder", "aspen"].map(|name| with_a_chat(&hub, &repo, name));
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the chat", |ui| ui.view().selected() == Some(&showing) && ui.has("send"));
    refuse(&hub);
    fail(&mut ui, &going);
    ui.hover("send");
    tab_to(&mut ui, &"dismiss".into());
    ui.cx.executor().advance_clock(Duration::from_secs(7));
    assert!(ui.has(toast(&going)));
    ui.press("enter");
    assert!(!ui.has(toast(&going)));
    tab_to(&mut ui, &warning(&going));
    ui.press("enter");
    assert!(ui.has("retry"));
    ui.press("escape");
    assert!(!ui.has("retry"));
    assert!(ui.has(warning(&going)));
    assert_eq!(ui.view().selected(), Some(&showing));
}

#[gpui_kit::test]
fn a_burst_keeps_two_toasts_and_every_failure_until_the_workspace_recovers(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let repo = hub.project("signals");
    let [first, second, third, showing] =
        ["alder", "birch", "cedar", "aspen"].map(|name| with_a_chat(&hub, &repo, name));
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the chat", |ui| ui.view().selected() == Some(&showing) && ui.has("send"));
    refuse(&hub);
    for id in [&first, &second, &third] {
        fail(&mut ui, id);
    }
    assert!(!ui.has(toast(&first)));
    assert!(ui.has(warning(&first)));
    assert!(ui.has(toast(&second)));
    assert!(ui.has(toast(&third)));
    hub.on_worker_request(|_| None);
    hub.connector_with_seven()(&"elsewhere".into()).unwrap().workspace_archive(&third, false).unwrap();
    ui.wait("the archived row to leave", |ui| !ui.has(sidebar_row(&third)));
    assert!(!ui.has(toast(&third)));
    assert!(ui.has(toast(&second)));
}

#[gpui_kit::test]
fn retrying_a_forced_archive_asks_again_before_discarding_work(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let repo = hub.project("signals");
    let id = with_a_chat(&hub, &repo, "alder");
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the chat", |ui| ui.view().selected() == Some(&id) && ui.has("send"));
    hub.on_worker_request(|request| {
        let WorkerRequest::RemoveWorkspace(removal) = request else { return None };
        let error = if removal.force {
            ApiError::new(ErrorCode::Worker, "the folder is in use")
        } else {
            ApiError::new(ErrorCode::NeedsForce, "Uncommitted changes in alder")
        };
        Some(WorkerAnswer::Now(Err(error)))
    });
    ui.press("secondary-shift-a");
    ui.wait("the warning before discarding changes", |ui| ui.asked().is_some());
    assert!(!ui.has(toast(&id)));
    ui.click_label("Archive anyway");
    ui.wait("the archive refusal", |ui| ui.has(warning(&id)));
    ui.click(warning(&id));
    ui.click("retry");
    ui.wait("the same safeguard on retry", |ui| ui.asked().is_some());
    assert!(!ui.has(toast(&id)));
    assert!(!ui.has(warning(&id)));
    ui.click("archive-anyway-keep");
    assert_eq!(hub.workspace_record(&id).status, WorkspaceStatus::Ready);
}

#[gpui_kit::test]
fn a_long_refusal_keeps_the_full_reason_and_both_actions_on_the_row(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let repo = hub.project("signals");
    let id = with_a_chat(&hub, &repo, "alder");
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the chat", |ui| ui.view().selected() == Some(&id) && ui.has("send"));
    let reason = "The worktree is still open.\n".repeat(30) + "Close the editor.";
    let said = reason.clone();
    hub.on_worker_request(move |request| {
        matches!(request, WorkerRequest::RemoveWorkspace(_))
            .then(|| WorkerAnswer::Now(Err(ApiError::new(ErrorCode::Worker, said.clone()))))
    });
    fail(&mut ui, &id);
    assert!(ui.bounds(toast(&id)).size.height < px(120.0));
    ui.click(warning(&id));
    assert!(ui.shows_label("archive-reason", &reason));
    assert!(ui.bounds("archive-reason").bottom() < ui.bounds("retry").top());
    let dismiss = ui.labelled("Dismiss").pop().unwrap();
    ui.click_at(dismiss.bounds().center());
    assert!(!ui.has(warning(&id)));
    assert!(!ui.has(toast(&id)));
    assert_eq!(hub.asked().count("Workspaces.archive"), 1);
}
