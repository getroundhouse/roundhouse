use client_core::records::Snapshot;
use client_core::restarting::Restarting;
use client_core::tool_servers::{ChatToolServers, Offered, Reload, ReloadBy, ReloadRequest};
use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::{
    App, Context, FocusHandle, InteractiveElement as _, MouseButton, ParentElement as _, Pixels, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, WeakEntity, Window, div, px,
};
use look::{ButtonKind, ControlSize, IconSizing as _, Side};
use protocol::capability::setup::ServerName;
use protocol::client::chat_controls::ChatControlsClient;
use protocol::model::{ProjectId, RunId, ToolServerId, ToolSignInId};

use super::super::usage::card_over;
use super::inspector::Inspector;
use crate::tool_sign_in::{SignInTo, ToolSigningIn, UnderWay};
use crate::workspace_pane::composer::{Hub, Slot, middle};
use crate::workspace_pane::{PaneEvent, WorkspacePane};

/// About ten rows, so a long list stays in the window.
pub(super) const MOST_HEIGHT: Pixels = px(360.0);

impl WorkspacePane {
    /// It's one of Tab's stops, since its card has buttons.
    pub(in crate::workspace_pane) fn plug(&self, window: &Window, cx: &mut Context<Self>) -> Option<Slot> {
        let signing_in = self.tool_sign_in.read(cx);
        let sign_in = signing_in.under_way(&self.workspace().project_id).and_then(UnderWay::of_a_server);
        let chat = self.controls()?;
        let servers = ChatToolServers::of(self.shown.all(), chat, sign_in.as_ref(), self.reload_request)?;
        let id = chat.id.clone();
        let colors = look::colors(cx);
        let color = if servers.needs_sign_in() { colors.warning } else { colors.text_muted };
        let icon = Icon::new(IconName::Plug).sized(look::IconSize::Large, window).text_color(color);
        // A press on it leaves the focus in the composer.
        let plug = middle()
            .size(Slot::SIZE.height(window))
            .child(icon)
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default());
        // Said in words too, since a colour alone says nothing to someone who can't see it.
        let said = servers.said();
        let offers = Offers {
            pane: cx.weak_entity(),
            signing_in: self.tool_sign_in.downgrade(),
            project: self.workspace().project_id.clone(),
            off: self.hub == Hub::Away,
            records: self.shown.all().clone(),
            agent_name: self.agent().map(|agent| agent.name),
        };
        let kind = if servers.offers() { look::hover_card_with_a_button } else { look::hover_card };
        let hover = card_over(kind("mcp-hover"), plug)
            .dismissible()
            .on_focus(Role::Group, said.clone(), servers.each_said())
            .content(move |_, window, cx| Inspector::card(&id, &servers, &offers, window, cx));
        Some(Slot::holding(div().id("mcp").role(Role::Status).aria_label(said).child(hover).test_support(), window))
    }

    fn sign_in_to(&mut self, server: &ToolServerId, cx: &mut Context<Self>) {
        if let Some(server) = self.shown.all().tool_server(server) {
            let again = SignInTo::again(server);
            self.tool_sign_in.update(cx, |signing_in, cx| signing_in.start(&self.workspace().project_id, again, cx));
        }
    }

    /// The row says how that goes, as the agent says it's starting and then what came of it.
    fn reload_tool_server(&mut self, server: ServerName, cx: &mut Context<Self>) {
        let Some(chat) = self.controls().map(|chat| chat.id.clone()) else { return };
        let asking = self.linked.send(|api: ChatControlsClient| api.reload_tool_server(chat, server));
        cx.spawn(async move |this, cx| {
            let Err(e) = client_core::refusals::edited(asking.await) else { return };
            let _ = this.update(cx, |pane, cx| {
                if e.is_unsupported() {
                    pane.reload_request = ReloadRequest::UnknownToTheHub;
                    cx.notify();
                }
                cx.emit(PaneEvent::Error(client_core::refusals::couldnt("reload it", &e)));
            });
        })
        .detach();
    }

    /// The new run has every server of the hub's.
    fn restart_for(&mut self, server: String, run: RunId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.controls().map(|chat| chat.id.clone()) else { return };
        self.restart_agent(chat, run, Restarting::ToReload(server), false, window, cx);
    }
}

pub(super) struct Offers {
    pane: WeakEntity<WorkspacePane>,
    signing_in: WeakEntity<ToolSigningIn>,
    project: ProjectId,
    off: bool,
    pub(super) records: Snapshot,
    pub(super) agent_name: Option<String>,
}

pub(super) enum ReloadAt {
    Row(SharedString),
    Tools { back: FocusHandle },
}

impl Offers {
    pub(super) fn sign_in(&self, server: &ToolServerId, name: &str, cx: &App) -> look::Button {
        let (pane, to) = (self.pane.clone(), server.clone());
        let id = SharedString::from(format!("mcp-sign-in-{server}"));
        let button = look::button(id, ButtonKind::Outlined, ControlSize::Small, "Sign in");
        if let Some(signing) = self.signing_in.upgrade()
            && let Some(current) = signing.read(cx).blocking_for(&self.project, server)
        {
            let why = current.why_wait();
            return button.off(true).tooltip(why.clone()).accessibility_label(format!("Sign in to {name}. {why}"));
        }
        button.accessibility_label(format!("Sign in to {name}")).off(self.off).on_click(move |_, _, cx| {
            let _ = pane.update(cx, |pane, cx| pane.sign_in_to(&to, cx));
        })
    }

    pub(super) fn signing_in(
        &self,
        id: &ToolSignInId,
        can_reopen: bool,
        name: &str,
    ) -> (Option<look::Button>, look::Button) {
        let during = |button: look::Button, act: fn(&mut ToolSigningIn, &ToolSignInId, &mut Context<ToolSigningIn>)| {
            let (signing_in, id) = (self.signing_in.clone(), id.clone());
            button.on_click(move |_, _, cx| {
                let _ = signing_in.update(cx, |signing_in, cx| {
                    if signing_in.pending(&id) {
                        act(signing_in, &id, cx);
                    }
                });
            })
        };
        let reopen = can_reopen.then(|| {
            let button = look::icon_button("mcp-reopen", ButtonKind::Quiet, ControlSize::Small, IconName::ExternalLink)
                .stands_out(&[Side::Left, Side::Right])
                .tooltip("Open sign-in page again")
                .accessibility_label(format!("Open sign-in page for {name} again"));
            during(button, |signing_in, id, cx| signing_in.open_page(id, cx))
        });
        let cancel = look::button("mcp-end-sign-in", ButtonKind::Outlined, ControlSize::Small, "Cancel")
            .accessibility_label(format!("Cancel sign-in to {name}"));
        (reopen, during(cancel, ToolSigningIn::put_away))
    }

    pub(super) fn reload(&self, reload: &Reload, name: &str, at: ReloadAt) -> look::Button {
        let (pane, by, name) = (self.pane.clone(), reload.by.clone(), name.to_string());
        let id = SharedString::from(match &by {
            ReloadBy::Connecting(server) => format!("mcp-reload-{server}"),
            ReloadBy::Restarting(_) => format!("mcp-reload-{name}"),
        });
        let arrow = |icon| look::icon_button(id.clone(), ButtonKind::Quiet, ControlSize::Small, icon);
        let button = match reload.offered {
            Offered::Reload => {
                let button = match &at {
                    ReloadAt::Row(row) => arrow(IconName::RotateCw).tooltip("Reload").shown_while_over(row.clone()),
                    ReloadAt::Tools { .. } => look::button(id, ButtonKind::Outlined, ControlSize::Small, "Reload"),
                };
                button.accessibility_label(format!("Reload {name}"))
            }
            Offered::ConnectNow | Offered::Retry => {
                let icon =
                    if reload.offered == Offered::ConnectNow { IconName::ArrowRight } else { IconName::RotateCw };
                arrow(icon)
                    .stands_out(&[Side::Left, Side::Right])
                    .tooltip("Connect now")
                    .accessibility_label(format!("Connect {name} now"))
            }
        };
        button.off(self.off).on_click(move |_, window, cx| {
            // The footer disappears while the agent reconnects. Keep keyboard focus in the card.
            if let ReloadAt::Tools { back } = &at {
                back.focus(window, cx);
            }
            let _ = pane.update(cx, |pane, cx| match &by {
                ReloadBy::Connecting(server) => pane.reload_tool_server(server.clone(), cx),
                ReloadBy::Restarting(run) => pane.restart_for(name.clone(), *run, window, cx),
            });
        })
    }
}
