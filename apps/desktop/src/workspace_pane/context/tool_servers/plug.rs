use client_core::records::Snapshot;
use client_core::restarting::Restarting;
use client_core::tool_servers::{ChatToolServers, Offered, Reload, ReloadBy, ReloadRequest};
use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::{
    Context, InteractiveElement as _, MouseButton, ParentElement as _, Pixels, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, WeakEntity, Window, div, px,
};
use look::IconSizing as _;
use protocol::capability::setup::ServerName;
use protocol::client::agent::SessionReloadToolServer;
use protocol::model::{RunId, ToolServerId};

use super::super::usage::card_over;
use super::inspector::Inspector;
use crate::tool_sign_in::{SignInTo, UnderWay};
use crate::workspace_pane::composer::{Hub, Slot, middle};
use crate::workspace_pane::{PaneEvent, WorkspacePane};

/// About ten rows, so a long list stays in the window.
pub(super) const MOST_HEIGHT: Pixels = px(360.0);

impl WorkspacePane {
    /// It's one of Tab's stops, since its card has buttons.
    pub(in crate::workspace_pane) fn plug(&self, window: &Window, cx: &mut Context<Self>) -> Option<Slot> {
        let sign_in = self.tool_sign_in.read(cx).under_way().and_then(UnderWay::of_a_server);
        let session = self.session()?;
        let servers = ChatToolServers::of(self.shown.all(), session, sign_in.as_ref(), self.reload_request)?;
        let id = session.id.clone();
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
            off: self.hub == Hub::Away,
            records: self.shown.all().clone(),
            from: self.agent().map_or_else(|| "From the agent".to_string(), |agent| format!("From {}", agent.name)),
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
            self.tool_sign_in.update(cx, |signing_in, cx| signing_in.start(again, cx));
        }
    }

    /// The row says how that goes, as the agent says it's starting and then what came of it.
    fn reload_tool_server(&mut self, server: ServerName, cx: &mut Context<Self>) {
        let Some(session) = self.session().map(|session| session.id.clone()) else { return };
        let asking = self.linked.ask(SessionReloadToolServer { id: session, server });
        cx.spawn(async move |this, cx| {
            let Err(e) = asking.recv().await else { return };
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
        let Some(session) = self.session().map(|session| session.id.clone()) else { return };
        self.restart_agent(session, run, Restarting::ToReload(server), false, window, cx);
    }
}

pub(super) struct Offers {
    pane: WeakEntity<WorkspacePane>,
    off: bool,
    pub(super) records: Snapshot,
    pub(super) from: String,
}

impl Offers {
    pub(super) fn sign_in(&self, server: &ToolServerId, name: &str) -> look::Button {
        let (pane, to) = (self.pane.clone(), server.clone());
        let id = SharedString::from(format!("mcp-sign-in-{server}"));
        look::button(id, look::ButtonKind::Outlined, look::ControlSize::Small, "Sign in")
            .accessibility_label(format!("Sign in to {name}"))
            .off(self.off)
            .on_click(move |_, _, cx| {
                let _ = pane.update(cx, |pane, cx| pane.sign_in_to(&to, cx));
            })
    }

    pub(super) fn reload(&self, reload: &Reload, name: &str, row: &SharedString) -> look::Button {
        let (pane, by, name) = (self.pane.clone(), reload.by.clone(), name.to_string());
        let id = SharedString::from(match &by {
            ReloadBy::Connecting(server) => format!("mcp-reload-{server}"),
            ReloadBy::Restarting(_) => format!("mcp-reload-{name}"),
        });
        let arrow = || {
            look::icon_button(id.clone(), look::ButtonKind::Quiet, look::ControlSize::Small, IconName::RotateCw)
                .tooltip("Reload")
        };
        let button = match reload.offered {
            Offered::Plainly => {
                look::button(id.clone(), look::ButtonKind::Outlined, look::ControlSize::Small, "Reload")
            }
            Offered::Quietly => arrow().shown_while_over(row.clone()),
            Offered::Always => arrow(),
        };
        button.accessibility_label(format!("Reload {name}")).off(self.off).on_click(move |_, window, cx| {
            let _ = pane.update(cx, |pane, cx| match &by {
                ReloadBy::Connecting(server) => pane.reload_tool_server(server.clone(), cx),
                ReloadBy::Restarting(run) => pane.restart_for(name.clone(), *run, window, cx),
            });
        })
    }
}
