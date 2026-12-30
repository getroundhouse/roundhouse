use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, ElementId, Pixels, TestAppContext};
use protocol::model::{SetupStatus, WorkspaceId, WorkspaceStatus};
use test_hub::TestHub;

use super::{Ui, wait_until, with_a_chat};

/// The window shows 15, and few enough that a test makes them quickly.
pub(crate) const MORE_THAN_FIT: usize = 24;

/// The hub stamps those times from the machine's clock, which reads the same for two things done within a millisecond,
/// and a workspace whose time ties with another's would be listed below it.
pub(crate) fn after_every_workspace(ui: &Ui) {
    let latest = ui.view().records().workspaces().iter().map(|w| w.last_active_at_ms()).max().unwrap_or(i64::MIN);
    wait_until("the clock to pass every workspace's last activity", || hub::store::now_ms() > latest);
}

fn last_active(ui: &Ui, workspaces: &[WorkspaceId]) -> Vec<i64> {
    let view = ui.view();
    let at = |id: &WorkspaceId| {
        view.records().workspace(id).map(protocol::client::chat_lists::WorkspaceRow::last_active_at_ms)
    };
    workspaces.iter().map(|id| at(id).unwrap_or_else(|| panic!("the app has no record of {id:?}"))).collect()
}

/// The last made is at the top. The hub goes with the test, so it's returned to be kept.
pub(crate) fn three_workspaces_on_a_hub(cx: &mut TestAppContext) -> (TestHub, Ui<'_>, [WorkspaceId; 3]) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let made = ["first", "second", "third"].map(|name| with_a_chat(&hub, &project, name));
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("every workspace", |ui| ui.view().visible_workspaces().len() == 3);
    let times = last_active(&ui, &made);
    assert!(times.windows(2).all(|pair| pair[0] < pair[1]), "each made after the one before: {times:?}");
    (hub, ui, made)
}

/// A workspace's mark moves while its setup is running, so until it has ended nothing could be seen to come to rest.
pub(crate) fn wait_out_setup(ui: &mut Ui) {
    ui.wait("every workspace's setup to end", |ui| {
        ui.view()
            .records()
            .workspaces()
            .iter()
            .all(|w| matches!(w.setup, SetupStatus::Succeeded | SetupStatus::Failed { .. }))
    });
}

/// Updates `workspace`'s activity on `hub` so it is newer than every other workspace's, and waits for the app to hear
/// it.
pub(crate) fn worked_in(hub: &TestHub, ui: &mut Ui, workspace: &WorkspaceId) {
    let latest = ui.view().records().workspaces().iter().map(|w| w.last_active_at_ms()).max().unwrap_or(0);
    let at = latest + 1;
    hub.update_workspace(workspace, |w| w.user_active_at_ms = Some(at));
    ui.wait("the workspace activity", |ui| {
        ui.view().records().workspace(workspace).and_then(|w| w.user_active_at_ms) == Some(at)
    });
}

pub(crate) fn archive_elsewhere(hub: &TestHub, workspace: &WorkspaceId) {
    hub.update_workspace(workspace, |w| w.status = WorkspaceStatus::Archived);
}

pub(crate) fn top(ui: &mut Ui, row: ElementId) -> Pixels {
    ui.frame();
    ui.cx.update_window(ui.handle, |_, window, _| window.find(row).bounds().top()).unwrap()
}

pub(crate) fn order<const N: usize>(
    ui: &mut Ui,
    row: fn(&WorkspaceId) -> ElementId,
    workspaces: &[WorkspaceId; N],
) -> Vec<WorkspaceId> {
    let mut drawn: Vec<(Pixels, WorkspaceId)> = workspaces.iter().map(|id| (top(ui, row(id)), id.clone())).collect();
    drawn.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    drawn.into_iter().map(|(_, id)| id).collect()
}
