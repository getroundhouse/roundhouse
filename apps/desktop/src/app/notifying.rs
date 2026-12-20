use std::collections::HashSet;
use std::time::{Duration, Instant};

use gpui_kit::{App, Context, SystemNotification, SystemNotificationResponse};
use protocol::link::Link;
use protocol::model::WorkspaceId;

use super::AppView;
use crate::notifications::Watch;

/// The least time between sounds, so several chats coming to need the person together sound once.
pub(super) const SOUNDS_APART: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(super) struct Telling {
    watch: Watch,
    /// By the app's clock, which a test can move.
    sounded_at: Option<Instant>,
}

impl AppView {
    /// Tells of chats that have come to need the person, after anything that changes the records or which chat is being
    /// read.
    pub(super) fn tell_of_needs(&mut self, cx: &mut Context<Self>) {
        if !self.visible {
            return;
        }
        let reading = self.selected_pane().and_then(|pane| pane.read(cx).chat_being_read().cloned());
        let listed: HashSet<WorkspaceId> = self.visible_workspaces().into_iter().map(|w| w.id.clone()).collect();
        let sessions = self.records.every_session().filter(|s| listed.contains(&s.workspace_id));
        let changes = self.telling.watch.look(sessions, reading.as_ref());
        // Before what's told, since reading a chat that already needed the person as the app opened lowers the count
        // and tells of nothing.
        crate::dock::show_badge(self.telling.watch.workspaces_needing(), cx);
        if changes.came.is_empty() && changes.went.is_empty() {
            return;
        }
        let settings = crate::settings::get(cx);
        let now = cx.background_executor().now();
        let may_sound = self.telling.sounded_at.is_none_or(|at| now.duration_since(at) >= SOUNDS_APART);
        if settings.play_sound && !changes.came.is_empty() && may_sound {
            self.telling.sounded_at = Some(now);
            crate::sounds::play(&settings.sound, cx);
        }
        // The chat's link, which every release writes the same, so whichever run of the app hears a click on its
        // notification, such as one an update restarted, can show the chat, and a newer one for the chat replaces it.
        let tag = |chat| Link::Session(chat).to_string();
        for chat in changes.went {
            cx.dismiss_system_notification(&tag(chat)).detach();
        }
        if settings.notify {
            for came in changes.came {
                let Some(workspace) = self.records.workspace(&came.workspace) else { continue };
                let body = match &came.title {
                    Some(title) => format!("{}: {title}", came.why.said()),
                    None => came.why.said().to_string(),
                };
                let title = workspace.label().to_string().into();
                cx.show_system_notification(SystemNotification {
                    tag: tag(came.chat).into(),
                    title,
                    body: body.into(),
                    actions: Vec::new(),
                });
            }
        }
    }
}

/// Shows the chat a notification told of, on whichever open hub has it, which the window may be in the menu bar for. A
/// chat of a hub with no view open, or one that's gone, only brings the app forward.
pub(crate) fn clicked(response: &SystemNotificationResponse, cx: &mut App) {
    let Ok(Link::Session(chat)) = response.tag.parse() else { return };
    // Some platforms keep a notification in their list once it is clicked.
    cx.dismiss_system_notification(&response.tag).detach();
    crate::menu_bar::come_back(cx);
    let shown = super::hubs::shown_view(cx);
    let others = shown.as_ref().map_or_else(Vec::new, |shown| super::hubs::other_views(shown.entity_id(), cx));
    let found = shown.into_iter().chain(others).find_map(|view| {
        let workspace = view.read(cx).records.session(&chat)?.workspace_id.clone();
        Some((view, workspace))
    });
    let Some((view, workspace)) = found else { return };
    let (handle, remote) = view.read_with(cx, |view, _| (view.window, view.hub.remote.clone()));
    let _ = handle.update(cx, |_, window, cx| {
        window.activate_window();
        super::hubs::select(remote, window, cx);
        view.update(cx, |view, cx| view.go_to(client_ui::Destination::Chat(workspace, chat), window, cx));
    });
}
