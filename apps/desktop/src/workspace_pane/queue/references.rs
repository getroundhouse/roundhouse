use client_core::RecordsFeed;
use client_ui::references::References;
use gpui_kit::Context;
use protocol::model::WorkspaceId;

use crate::workspace_pane::{PaneEvent, WorkspacePane};

/// What's known of the pull requests the chat's queue names, as its transcript knows those it names, which draws the
/// pane again when the hub's word on one changes. Each is in sight while it's drawn, since the queue is drawn only
/// while the chat is shown.
pub(in crate::workspace_pane) fn references(
    workspace: WorkspaceId,
    records: &RecordsFeed,
    cx: &mut Context<WorkspacePane>,
) -> References<()> {
    let (changed, go_to) = (cx.weak_entity(), cx.weak_entity());
    let references = References::new(
        workspace,
        move |_, cx| {
            let _ = changed.update(cx, |_, cx| cx.notify());
        },
        move |workspace, cx| {
            let _ = go_to.update(cx, |_, cx| cx.emit(PaneEvent::GoTo(client_ui::Destination::Workspace(workspace))));
        },
        |(), _| true,
    );
    references.follow_records(records.clone());
    references
}
