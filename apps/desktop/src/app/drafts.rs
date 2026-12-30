use client_core::Drafts;
use gpui_kit::{Context, Task};

use super::AppView;
use crate::workspace_pane::WorkspacePane;

pub(super) fn follow_drafts(drafts: &Drafts, cx: &mut Context<AppView>) -> Task<()> {
    let caught_up = drafts.caught_up().clone();
    cx.spawn(async move |this, cx| {
        while caught_up.recv_async().await.is_ok() {
            let shown = this.update(cx, |t, cx| {
                for pane in t.panes.values() {
                    if pane.read(cx).needs_chat_reads() {
                        pane.update(cx, WorkspacePane::take_drafts_from_elsewhere);
                    }
                }
                t.show_kept_in_draft(cx);
            });
            if shown.is_err() {
                return;
            }
        }
    })
}
