use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{App, Context, Entity, SystemNotification, SystemNotificationResponse, Task};
use protocol::client::chat_lists::ChatNeeds;
use protocol::client::chat_references::Reference;
use protocol::client::chats::ChatsClient;
use protocol::client_to_hub::INITIAL_READ;
use protocol::link::Link;
use protocol::model::{ChatId, WorkspaceId};

use super::AppView;
use crate::notifications::Watch;

/// The least time between sounds, so several chats coming to need the person together sound once.
pub(super) const SOUNDS_APART: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(super) struct Telling {
    watch: Watch,
    pub(super) needs: Option<Arc<ChatNeeds>>,
    pub(super) badge: usize,
    /// By the app's clock, which a test can move.
    sounded_at: Option<Instant>,
}

impl AppView {
    pub(super) fn follow_needs(hub: &client_core::Hub, cx: &mut Context<Self>) -> Task<()> {
        let watch = hub.chat_needs();
        cx.spawn(async move |this, cx| {
            loop {
                let current = watch.fresh();
                let updated = this.update(cx, |app, cx| {
                    if current.is_err() {
                        app.telling.watch = Watch::default();
                    }
                    app.telling.needs = current.ok().flatten();
                    app.tell_of_needs(cx);
                });
                if updated.is_err() || watch.changed().recv_async().await.is_err() {
                    break;
                }
            }
        })
    }

    pub(super) fn tell_of_needs(&mut self, cx: &mut Context<Self>) {
        if !self.visible {
            return;
        }
        crate::dock::show_badge(self.telling.badge, cx);
        let Some(needs) = &self.telling.needs else { return };
        if !self.is_connected() {
            return;
        }
        let reading = self.selected_pane().and_then(|pane| pane.read(cx).chat_being_read().cloned());
        let changes = self.telling.watch.look(needs, reading.as_ref());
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
        let tag = |chat| Link::Chat(chat).to_string();
        for chat in changes.went {
            cx.dismiss_system_notification(&tag(chat)).detach();
        }
        if settings.notify {
            for came in changes.came {
                let body = match &came.title {
                    Some(title) => format!("{}: {title}", came.why.said()),
                    None => came.why.said().to_string(),
                };
                cx.show_system_notification(SystemNotification {
                    tag: tag(came.chat).into(),
                    title: came.workspace_label.into(),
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
    let Ok(Link::Chat(chat)) = response.tag.parse() else { return };
    // Some platforms keep a notification in their list once it is clicked.
    cx.dismiss_system_notification(&response.tag).detach();
    crate::menu_bar::come_back(cx);
    let shown = super::hubs::shown_view(cx);
    let others = shown.as_ref().map_or_else(Vec::new, |shown| super::hubs::other_views(shown.entity_id(), cx));
    let views = shown.into_iter().chain(others).collect::<Vec<_>>();
    for view in &views {
        let app = view.read(cx);
        if let Some(need) = app.telling.needs.as_ref().and_then(|needs| needs.chats.get(&chat)) {
            show(view, need.workspace.clone(), chat, cx);
            return;
        }
    }

    // After a restart the notification can outlive its reason. Ask only about its chat.
    let intent = super::hubs::begin_selection(cx);
    for view in views {
        let lookup =
            view.read(cx).linked.client::<ChatsClient>().reference(chat.clone()).until(Instant::now() + INITIAL_READ);
        let view = view.downgrade();
        cx.spawn(async move |cx| {
            let Ok(Reference::Found(row)) = lookup.snapshot().await else { return };
            cx.update(|cx| {
                if super::hubs::selection_current(intent, cx)
                    && let Some(view) = view.upgrade()
                {
                    show(&view, row.workspace_id, row.id, cx);
                }
            });
        })
        .detach();
    }
}

fn show(view: &Entity<AppView>, workspace: WorkspaceId, chat: ChatId, cx: &mut App) {
    let (handle, remote) = view.read_with(cx, |view, _| (view.window, view.hub.remote.clone()));
    let _ = handle.update(cx, |_, window, cx| {
        window.activate_window();
        super::hubs::select(remote, window, cx);
        view.update(cx, |view, cx| view.go_to(client_ui::Destination::Chat(workspace, chat), window, cx));
    });
}
