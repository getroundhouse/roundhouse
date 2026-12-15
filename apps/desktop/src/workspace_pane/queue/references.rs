use client_core::RecordsFeed;
use client_ui::references::References;
use gpui_kit::Context;
use protocol::model::WorkspaceId;

use crate::workspace_pane::{PaneEvent, WorkspacePane};

/// The composer and its queue redraw together when the hub answers about a proposal or a pull request.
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
        move |target, cx| {
            let _ = go_to.update(cx, |_, cx| cx.emit(PaneEvent::GoTo(target)));
        },
        |(), _| true,
    );
    references.links.follow_records(records.clone());
    references
}
