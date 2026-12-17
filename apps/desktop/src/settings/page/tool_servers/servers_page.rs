use client_core::records::Snapshot;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::{App, Context, Entity, IntoElement, RenderOnce, Window};
use protocol::model::Project;

use super::super::account_row::Columns;
use super::super::layout::{self, Collection};
use super::kept::Kept;
use super::{Asking, Body, OfHub, Page, PageId, Within, added, words};
use crate::tool_sign_in::ToolSigningIn;

pub(in super::super) fn page(project: &Project, hub: &OfHub) -> Page {
    let (records, asking, signing_in) = (hub.records.clone(), hub.asking.clone(), hub.tool_sign_in.clone());
    let page_project = project.clone();
    let draw = Box::new(move |within: &Within| {
        let (records, asking, signing_in) = (records.clone(), asking.clone(), signing_in.clone());
        ServersPage { project: page_project.clone(), records, asking, signing_in, within: within.clone() }
            .into_any_element()
    });
    let body = Body::Own { about: words::ABOUT, draw };
    Page { id: PageId::ToolServers(project.id.clone()), name: project.name.clone().into(), icon: Lucide::Plug, body }
}

#[derive(IntoElement)]
struct ServersPage {
    project: Project,
    records: Snapshot,
    asking: Option<Asking>,
    signing_in: Entity<ToolSigningIn>,
    within: Within,
}

pub(super) struct Drawing<'a> {
    pub(super) columns: Option<Columns>,
    pub(super) kept: &'a Entity<Kept>,
    pub(super) records: &'a Snapshot,
    pub(super) project: &'a Project,
}

impl Drawing<'_> {
    pub(super) fn can_ask(&self, cx: &App) -> bool {
        self.kept.read(cx).can_ask()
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
        let key = format!("settings-mcp-{}-{}", self.signing_in.entity_id(), self.project.id);
        let kept =
            window.use_keyed_state(key, cx, |window, cx| Kept::new(self.signing_in, self.project.clone(), window, cx));
        kept.update(cx, |kept, cx| {
            kept.records = self.records.clone();
            kept.project = self.project.clone();
            kept.asking = self.asking;
            kept.refresh_clients(cx);
        });
        let widths = Columns::balanced(self.within.width.min(layout::FORM), gpui_kit::px(200.0), window);
        let columns = Collection::new(self.within.width, false, widths).columns;
        let drawing = Drawing { columns, kept: &kept, records: &self.records, project: &self.project };
        added::list(&drawing, self.within.secondary_visible, window, cx)
    }
}
