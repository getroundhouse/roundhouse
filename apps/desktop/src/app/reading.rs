use client_core::marking::{self, Alerts, Mark};
use gpui_kit::{App, Context};
use protocol::client::chat_lists::{ChatRow, WorkspaceRow};
use protocol::model::WorkspaceId;

use super::AppView;
use crate::workspace_pane::OnScreen;

impl AppView {
    /// Only the pane `pane_to_draw` gives is drawn, unless Settings or Home is. `in_front` is kept for telling them
    /// again without asking the window.
    pub(super) fn read_on_screen(&mut self, in_front: bool, cx: &mut Context<Self>) {
        self.in_front = in_front;
        let hidden = !self.visible || self.settings_open() || !self.workspace_showing();
        let drawn = self.pane_to_draw().filter(|_| !hidden).map(|pane| pane.entity_id());
        let seen = if in_front { OnScreen::InFront } else { OnScreen::Behind };
        for (id, pane) in &self.panes {
            let on_screen = if Some(pane.entity_id()) == drawn { seen } else { OnScreen::No };
            if on_screen == OnScreen::No && !pane.read(cx).drawn() {
                continue;
            }
            if !pane.read(cx).needs_chat_reads()
                && let Some(shown) = self.opening.pane(&self.records, id)
            {
                pane.update(cx, |p, cx| p.set_records(shown, cx));
            }
            pane.update(cx, |p, cx| p.set_on_screen(on_screen, cx));
        }
        // Every change to the records comes through here too, so this is where a chat that needs the person is told of.
        self.tell_of_needs(cx);
    }

    pub(super) fn read_on_screen_now(&mut self, cx: &mut Context<Self>) {
        // Not in front when it can't tell, so nothing is read that may not have been seen.
        let in_front = self.in_front(cx).unwrap_or(false);
        self.read_on_screen(in_front, cx);
    }

    /// The key window, which another app takes when it comes in front, unlike the main window. `None` when it can't
    /// tell, such as in the middle of updating the window.
    fn in_front(&self, cx: &mut App) -> Option<bool> {
        self.window.update(cx, |_, window, _| window.is_window_active()).ok()
    }

    pub fn has_unread(&self, id: &WorkspaceId, cx: &App) -> bool {
        self.records.workspace(id).is_some_and(|row| self.row_alerts(row, cx).unread > 0)
    }

    pub(crate) fn row_alerts(&self, row: &WorkspaceRow, cx: &App) -> Alerts {
        // The index and the pane can catch up in either order. Never discount another chat's reply.
        let pending = row.activity.unread == 1
            && self.panes.get(&row.id).is_some_and(|pane| {
                let pane = pane.read(cx);
                let mut unread = pane.chats().iter().filter(|chat| chat.is_open() && chat.unread());
                unread.next().is_some_and(|chat| !pane.shows_unread(chat)) && unread.next().is_none()
            });
        let alerts = Alerts::workspace(row);
        if pending { alerts.after_read() } else { alerts }
    }

    pub(super) fn workspace_marking(&self, id: &WorkspaceId, cx: &App) -> Option<(Mark, Vec<ChatRow>)> {
        let pane = self.panes.get(id)?.read(cx);
        marking::workspace_marking(pane.chats(), |chat| pane.shows_unread(chat))
    }

    /// Marks `chats` from the copies the menu had when it was drawn, so a reply that has come since is left as it is
    /// rather than read unseen.
    pub fn mark_chats(&mut self, mark: Mark, chats: Vec<ChatRow>, cx: &mut Context<Self>) {
        if !self.is_connected() {
            return;
        }
        let marking = mark.chats(&self.linked, chats);
        cx.spawn(async move |this, cx| {
            if let Err(e) = marking.recv().await {
                let said = mark.couldnt_mark_the_workspace(&e);
                let _ = this.update(cx, |t, cx| t.show_error(said, cx));
            }
        })
        .detach();
    }
}
