use client_core::records::Snapshot;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::v_flex;
use gpui_kit::{App, IntoElement, ParentElement as _, RenderOnce, Styled as _, Window};

use super::super::{Asking, Body, OfHub, Page, PageId, Within};
use super::management;

const ABOUT: &str = "Where new workspaces run, which projects can use each provider and how agents sign in to GitHub.";
pub(in super::super) fn page(hub: &OfHub) -> Page {
    let (records, asking) = (hub.records.clone(), hub.asking.clone());
    let draw = Box::new(move |within: &Within| {
        ProvidersPage { within: within.clone(), records: records.clone(), asking: asking.clone() }.into_any_element()
    });
    Page {
        id: PageId::Providers,
        name: "Machine providers".into(),
        icon: Lucide::Server,
        body: Body::Own { about: ABOUT, draw },
    }
}

#[derive(IntoElement)]
struct ProvidersPage {
    within: Within,
    records: Snapshot,
    asking: Option<Asking>,
}

impl RenderOnce for ProvidersPage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let width = self.within.width;
        let key = format!("providers-panel-{}", self.within.chosen.entity_id());
        let state = window.use_keyed_state(key, cx, |_, _| management::State::default());
        let editor = management::Editor {
            hub_name: self.within.hub_name,
            records: self.records,
            asking: self.asking,
            selection: self.within.provider,
            state,
        };
        let (limit, body) = editor.content(width, window, cx);
        v_flex().w_full().max_w(limit).gap(look::Space::Large).child(body)
    }
}
