use client_core::records::Snapshot;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::{App, IntoElement, ParentElement as _, RenderOnce, Window, div};

use super::super::{Asking, Body, OfHub, Page, PageId, Within};
use super::management;

const ABOUT: &str =
    "Local storage, where workspaces run, which projects can use each provider and how agents sign in to GitHub.";
pub(in super::super) fn page(
    hub: &OfHub,
    switches: Option<(Option<client_core::Round>, protocol::client::switches::Switches)>,
) -> Page {
    let local_github = switches.and_then(|(round, settings)| settings.local_project_github.map(|on| (round, on)));
    let (records, asking) = (hub.records.clone(), hub.asking.clone());
    let draw = Box::new(move |within: &Within| {
        ProvidersPage { local_github, within: within.clone(), records: records.clone(), asking: asking.clone() }
            .into_any_element()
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
    local_github: Option<(Option<client_core::Round>, bool)>,
    records: Snapshot,
    asking: Option<Asking>,
}

impl RenderOnce for ProvidersPage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (providers, fresh) = match self.within.configurations(&self.records, window, cx) {
            Ok(list) => (list.value, list.fresh),
            Err(message) => return div().child(message),
        };
        let width = self.within.width;
        let key = format!("providers-panel-{}", self.within.chosen.entity_id());
        let state = window.use_keyed_state(key, cx, |_, _| management::State::default());
        let editor = management::Editor {
            within: self.within,
            records: self.records,
            providers,
            asking: self.asking.filter(|_| fresh),
            local_github: self.local_github,
            state,
        };
        editor.content(width, window, cx)
    }
}

impl Within {
    pub(in super::super) fn hub_link(
        &self,
        id: &'static str,
        name: Option<protocol::model::ProviderName>,
    ) -> look::Button {
        let within = self.clone();
        let label = if name.is_some() { "Edit provider on hub" } else { "Manage providers on hub" };
        look::button(id, look::ButtonKind::Quiet, look::ControlSize::Regular, label).icon(Lucide::Server).on_click(
            move |_, window, cx| {
                within.open_provider(
                    name.clone().map_or_default(super::super::screens::ProviderPage::General),
                    window,
                    cx,
                );
            },
        )
    }

    pub(in super::super) fn open_provider(
        &self,
        name: super::super::screens::ProviderPage,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.provider.update(cx, |target, cx| {
            *target = name;
            cx.notify();
        });
        self.show_page(PageId::Providers, window, cx);
    }

    pub(super) fn show_page(&self, page: PageId, window: &mut Window, cx: &mut App) {
        self.search.update(cx, |input, cx| input.set_value("", window, cx));
        self.chosen.update(cx, |target, cx| {
            *target = Some(page);
            cx.notify();
        });
    }
}
