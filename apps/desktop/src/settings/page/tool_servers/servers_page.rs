use client_core::records::Snapshot;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::{App, Context, Entity, IntoElement, RenderOnce, ScrollHandle, Window, px};

use super::super::account_row::Columns;
use super::super::layout::Collection;
use super::super::panel::OpenPanel;
use super::kept::Kept;
use super::{Asking, Body, OfHub, Page, PageId, Within, added, words};
use crate::tool_sign_in::ToolSigningIn;

/// Room for the server's address, and for `Key`.
pub(super) const COLUMNS: Columns = Columns { how: px(190.0), detail: px(190.0) };

pub(in super::super) fn page(hub: &OfHub) -> Page {
    let (records, asking, signing_in) = (hub.records.clone(), hub.asking.clone(), hub.tool_sign_in.clone());
    let draw = Box::new(move |within: &Within| {
        let (records, asking, signing_in) = (records.clone(), asking.clone(), signing_in.clone());
        ServersPage { records, asking, signing_in, within: within.clone() }.into_any_element()
    });
    let body = Body::Own { about: words::ABOUT, draw };
    Page { id: PageId::ToolServers, name: "MCP servers".into(), icon: Lucide::Plug, body }
}

#[derive(IntoElement)]
struct ServersPage {
    records: Snapshot,
    asking: Option<Asking>,
    signing_in: Entity<ToolSigningIn>,
    within: Within,
}

pub(super) struct Drawing<'a> {
    pub(super) layout: Collection,
    pub(super) kept: &'a Entity<Kept>,
    pub(super) records: &'a Snapshot,
    /// The page's scroll, to bring a panel into sight as it opens.
    pub(super) scroll: &'a ScrollHandle,
    pub(super) open_panel: &'a OpenPanel,
}

impl Drawing<'_> {
    /// Whether the hub's settings have arrived, so a hub that lists no server is known to have none.
    pub(super) fn arrived(&self) -> bool {
        self.records.hub_settings().is_some()
    }

    /// There's a hub, and its records have arrived.
    pub(super) fn can_ask(&self, cx: &App) -> bool {
        self.arrived() && self.kept.read(cx).can_ask()
    }

    pub(super) fn act(
        &self,
        act: fn(&mut Kept, &mut Window, &mut Context<Kept>),
    ) -> impl Fn(&mut Window, &mut App) + 'static {
        let kept = self.kept.clone();
        move |window, cx| kept.update(cx, |kept, cx| act(kept, window, cx))
    }
}

impl RenderOnce for ServersPage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // By the hub's sign-in, so it's never the state of a page of another hub's.
        let (of_hub, signing_in) = (("settings-mcp", self.signing_in.entity_id()), self.signing_in);
        let kept = window.use_keyed_state(of_hub, cx, |window, cx| Kept::new(signing_in, window, cx));
        let focus = self.within.focus.clone();
        kept.update(cx, |kept, _| kept.drawn(self.asking, focus));
        let (scroll, open_panel) = (&self.within.scroll, &self.within.open_panel);
        let layout = Collection::new(self.within.width, kept.read(cx).panel.is_some());
        let drawing = Drawing { layout, kept: &kept, records: &self.records, scroll, open_panel };
        added::list(&drawing, window, cx)
    }
}
