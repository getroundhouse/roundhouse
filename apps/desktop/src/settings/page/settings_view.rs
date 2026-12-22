use std::rc::Rc;

use client_core::records::Snapshot;
use client_core::{Hub, RecordsFeed, Round};
use client_ui::StatusBox;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::ScrollBounce;
use gpui_kit::component::input::InputState;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, ClickEvent, Entity, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    RenderOnce, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window,
    div,
};
use protocol::client::switches::Switches;

use super::navigation::Navigation;
use super::panel::OpenPanel;
use super::{agents, general, git, hub_lists, layout, notifications, permissions, providers, rows, sidebar, voice};
use crate::app::TOP_STRIP;
use crate::tool_sign_in::ToolSigningIn;
use crate::{CloseSettingsPanel, FindSetting};

pub(crate) const KEY_CONTEXT: &str = "Settings";

pub(crate) const FIND_KEY: &str = "secondary-f";

pub(crate) struct OfHub {
    pub(crate) opened: super::machines::Opened,
    pub(crate) manage: super::project::Manage,
    /// Kept while the hub is out of reach, and empty until they've arrived.
    pub(crate) records: Snapshot,
    /// `None` while there's no hub to ask.
    pub(crate) asking: Option<Asking>,
    pub(crate) tool_sign_in: Entity<ToolSigningIn>,
}

/// Client-core's copy of the hub's records has taken in the record an answer carries by the time the answer comes, so
/// what's read of it then needn't wait.
#[derive(Clone)]
pub(crate) struct Asking {
    pub(crate) hub: Hub,
    pub(crate) feed: RecordsFeed,
}

pub(super) type Back = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// `width` is how wide the sidebar it stands in for is, whether or not that's showing. `chosen` is kept by the app
/// while Settings shows, and `None` is the first page.
pub(crate) fn page(
    focus: &FocusHandle,
    width: Pixels,
    back: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    hub: OfHub,
    linked: Hub,
    chosen: Entity<Option<PageId>>,
) -> SettingsView {
    SettingsView {
        focus: focus.clone(),
        width,
        back: Rc::new(back),
        hub,
        linked,
        chosen,
        switcher: None,
        hub_name: String::new(),
        here: false,
    }
}

#[derive(IntoElement)]
pub(crate) struct SettingsView {
    switcher: Option<AnyElement>,
    hub_name: String,
    here: bool,
    pub(super) focus: FocusHandle,
    pub(super) width: Pixels,
    pub(super) back: Back,
    pub(super) hub: OfHub,
    linked: Hub,
    pub(super) chosen: Entity<Option<PageId>>,
}

impl SettingsView {
    fn provider_selection(
        &self,
        shown: Option<&Page>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<super::screens::ProviderPage> {
        let browsing =
            shown.is_some_and(|page| matches!(page.id, PageId::Agents | PageId::Providers | PageId::Machines(_)));
        let key = format!("hub-provider-{}-{browsing}", self.chosen.entity_id());
        window.use_keyed_state(key, cx, |_, _| super::screens::ProviderPage::List)
    }

    pub(crate) fn on_hub(mut self, switcher: AnyElement, name: String, here: bool) -> Self {
        self.switcher = Some(switcher);
        self.hub_name = name;
        self.here = here;
        self
    }
}

impl RenderOnce for SettingsView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // Kept only while Settings shows, so it opens with nothing typed.
        let search = window.use_keyed_state("settings-search", cx, |window, cx| {
            InputState::new(window, cx).placeholder(super::sidebar::SEARCH_SAYS)
        });
        let scroll = window.use_keyed_state("settings-scroll", cx, |_, _| ScrollHandle::new()).read(cx).clone();
        let chosen = self.chosen.read(cx).clone();
        let switches = hub_lists::switches(&self.linked, self.chosen.entity_id(), window, cx);
        let sections = found(sections(&self.hub, chosen.as_ref(), switches), &search.read(cx).value());
        let shown = shown(&sections, chosen);
        let navigation = Navigation::new(&self, shown, &search, window, cx);
        let second = shown.and_then(|page| sidebar::secondary(&sections, page, &navigation, window, cx));
        let provider = self.provider_selection(shown, window, cx);
        let open_panel = OpenPanel::default();
        let page = navigation.layout.page.map(|width| {
            let within = Within {
                linked: self.linked,
                hub_name: self.hub_name.clone(),
                here: self.here,
                chosen: self.chosen,
                provider,
                search: search.clone(),
                secondary_visible: second.is_some(),
                width: width - PAGE_INSET.size() * 2.0,
                focus: self.focus.clone(),
                scroll,
                open_panel: open_panel.clone(),
            };
            let body = match shown {
                Some(page) => settings_page(page, &within, window, cx).into_any_element(),
                None => nothing_found().into_any_element(),
            };
            div().flex_1().min_w_0().h_full().child(body)
        });
        let sidebar = navigation.layout.primary.map(|width| {
            let scope = sidebar::Scope { width, switcher: self.switcher, name: self.hub_name };
            sidebar::sidebar(&search, &sections, shown.map(|page| &page.id), &navigation, scope, window, cx)
        });
        let back = navigation.back(self.back, window);
        div()
            .id("settings")
            .key_context(KEY_CONTEXT)
            // With what's typed selected, as a search field does, so what's typed next takes its place.
            .on_action(move |_: &FindSetting, window, cx| {
                navigation.show_all(cx);
                search.update(cx, |search, cx| {
                    search.focus(window, cx);
                    search.select_all(window, cx);
                });
            })
            // Wherever the keyboard's focus is in Settings, since a panel with no field leaves it on Settings, or in
            // the search. With no panel open, Escape goes on to close Settings.
            .on_action(move |_: &CloseSettingsPanel, window, cx| {
                if !open_panel.close(window, cx) {
                    cx.propagate();
                }
            })
            .relative()
            .size_full()
            .flex()
            .child(takes_focus(&self.focus, window))
            .children(sidebar)
            .children(second)
            .children(page)
            .child(back)
    }
}

/// Takes focus only below the strip along the top, since taking focus marks a press as taken, and a press on the strip
/// has to reach the window to move it.
fn takes_focus(focus: &FocusHandle, window: &Window) -> impl IntoElement {
    div().absolute().top(TOP_STRIP.height(window)).left_0().right_0().bottom_0().track_focus(focus)
}

/// `None` for a setting that can't be read or changed just now, such as a hub's while it's out of reach.
type IsOn = Box<dyn Fn(&App) -> Option<bool>>;
type Set = Rc<dyn Fn(bool, &mut App)>;
type Chosen = Box<dyn Fn(&App) -> SharedString>;
type StatusBoxOf = Box<dyn Fn(&App) -> Option<StatusBox>>;
type Menu = Rc<dyn Fn(look::Menu, &mut Window, &mut App) -> look::Menu>;

pub(super) struct Setting {
    pub(super) name: &'static str,
    pub(super) does: &'static str,
    pub(super) control: Control,
    pub(super) status_box: Option<StatusBoxOf>,
}

pub(super) enum Control {
    Switch { is_on: IsOn, set: Set },
    Choice { id: &'static str, chosen: Chosen, menu: Menu },
    Microphone,
    Permission(crate::permissions::Permission),
}

impl Control {
    pub(super) fn ask_first(
        id: &'static str,
        of: fn(&crate::settings::Settings) -> client_core::this_device::Choice,
        set: fn(&mut crate::settings::Settings, client_core::this_device::Choice),
    ) -> Self {
        let menu = move |mut menu: look::Menu, _: &mut Window, cx: &mut App| {
            let chosen = of(&crate::settings::get(cx));
            for choice in client_core::this_device::Choice::ALL {
                let item = look::menu_row(choice.label()).chosen(choice == chosen);
                menu = menu
                    .row(item.on_choose(move |_, cx| crate::settings::change(cx, |settings| set(settings, choice))));
            }
            menu
        };
        Self::Choice {
            id,
            chosen: Box::new(move |cx| of(&crate::settings::get(cx)).label().into()),
            menu: Rc::new(menu),
        }
    }
}

impl Setting {
    pub(super) fn matches(&self, search: &str) -> bool {
        matches(search, &[self.name, self.does])
    }
}

/// Whether `search` is in any of `said`, in any case. A search of nothing is in everything.
fn matches(search: &str, said: &[&str]) -> bool {
    let search = search.trim().to_lowercase();
    said.iter().any(|said| said.to_lowercase().contains(&search))
}

/// A settings page, known by what it's for rather than by what it says.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum PageId {
    General,
    HubGeneral,
    ArchivedProjects,
    Voice,
    Notifications,
    Permissions,
    Agents,
    Models(super::ModelPage),
    Git,
    Providers,
    ToolServers(protocol::model::ProjectId),
    ProjectGeneral(protocol::model::ProjectId),
    Repositories(protocol::model::ProjectId),
    Machines(protocol::model::ProjectId),
    WorkspaceScripts(protocol::model::ProjectId),
}

impl PageId {
    pub(super) fn row_id(&self) -> SharedString {
        match self {
            PageId::ProjectGeneral(id)
            | PageId::Repositories(id)
            | PageId::Machines(id)
            | PageId::WorkspaceScripts(id)
            | PageId::ToolServers(id) => {
                return format!("settings-page-project-{id}").into();
            }
            PageId::ArchivedProjects => "settings-archived-projects",
            PageId::HubGeneral => "settings-page-hub-general",
            PageId::General => "settings-page-general",
            PageId::Voice => "settings-page-voice",
            PageId::Notifications => "settings-page-notifications",
            PageId::Permissions => "settings-page-permissions",
            PageId::Agents | PageId::Models(_) => "settings-page-agents",
            PageId::Git => "settings-page-git",
            PageId::Providers => "settings-page-providers",
        }
        .into()
    }
}

pub(super) struct Page {
    pub(super) id: PageId,
    pub(super) name: SharedString,
    pub(super) icon: Lucide,
    pub(super) body: Body,
}

pub(super) enum Body {
    /// A search narrows them to those that match it.
    Settings(Vec<Setting>),
    /// A search finds it whole, by the page's name or by what it's `about`, since a setting's row can't show it.
    Own { about: &'static str, draw: Draw },
}

type Draw = Box<dyn Fn(&Within) -> AnyElement>;

const PAGE_INSET: look::Space = look::Space::XXLarge;

#[derive(Clone)]
pub(super) struct Within {
    pub(super) linked: Hub,
    pub(super) hub_name: String,
    pub(super) here: bool,
    pub(super) chosen: Entity<Option<PageId>>,
    pub(super) provider: Entity<super::screens::ProviderPage>,
    pub(super) search: Entity<InputState>,
    pub(super) secondary_visible: bool,
    pub(super) width: Pixels,
    pub(super) focus: FocusHandle,
    pub(super) scroll: ScrollHandle,
    pub(super) open_panel: OpenPanel,
}

impl Page {
    /// Whether `search` left anything on the page.
    pub(super) fn narrow(&mut self, search: &str) -> bool {
        match &mut self.body {
            Body::Settings(settings) => {
                settings.retain(|setting| setting.matches(search));
                !settings.is_empty()
            }
            Body::Own { about, .. } => matches(search, &[&self.name, about]),
        }
    }
}

pub(super) struct Section {
    pub(super) heading: &'static str,
    pub(super) pages: Vec<Page>,
}

pub(super) fn sections(
    hub: &OfHub,
    chosen: Option<&PageId>,
    switches: Option<(Option<Round>, Switches)>,
) -> Vec<Section> {
    let mut pages = vec![general::app(), voice::page(), notifications::page()];
    pages.extend(permissions::page());
    let mut sections = vec![Section { heading: "This device", pages }];
    let pages =
        vec![general::hub(hub, switches), agents::page(hub, switches), git::page(hub), providers::page(hub, switches)];
    sections.push(Section { heading: "Hub settings", pages });
    let mut pages = super::project::pages(hub);
    pages.extend(super::archive::page(hub, chosen));
    if !pages.is_empty() {
        sections.push(Section { heading: "Projects", pages });
    }
    sections
}

/// A page with nothing left on it goes, and so does a heading with no page left under it.
pub(super) fn found(mut sections: Vec<Section>, search: &str) -> Vec<Section> {
    for section in &mut sections {
        section.pages.retain_mut(|page| page.narrow(search));
    }
    sections.retain(|section| !section.pages.is_empty());
    sections
}

/// The first page the search leaves, if it has left nothing on the chosen one, which stays chosen.
pub(super) fn shown(sections: &[Section], chosen: Option<PageId>) -> Option<&Page> {
    let pages = || sections.iter().flat_map(|section| &section.pages);
    let chosen = chosen.map(|id| if matches!(id, PageId::Models(_)) { PageId::Agents } else { id });
    chosen.and_then(|id| pages().find(|page| page.id == id)).or_else(|| pages().next())
}

/// Made of the kit's parts rather than its scrolling element, which keeps its handle to itself, since a page that
/// draws itself brings something into sight by `within`'s handle.
fn settings_page(page: &Page, within: &Within, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let on_it = v_flex()
        .flex_none()
        .w_full()
        .px(PAGE_INSET)
        .pt(TOP_STRIP.height(window) + look::Space::Large.size())
        .pb(look::Space::XXLarge);
    let on_it = match &page.body {
        Body::Settings(settings) => on_it.child(
            layout::page(layout::FORM)
                .gap(look::Space::Small)
                .child(h_flex().child(layout::title(page.name.clone(), window)))
                .child(v_flex().children(settings.iter().map(|setting| rows::row(setting, window, cx)))),
        ),
        Body::Own { draw, .. } => on_it.child(draw(within)),
    };
    let scrolled = div()
        .id("settings-body")
        .size_full()
        .overflow_y_scroll()
        .track_scroll(&within.scroll)
        .child(on_it)
        .test_support();
    let bounce = ScrollBounce::new("settings-bounce", &within.scroll, scrolled);
    div().relative().size_full().overflow_hidden().child(bounce).vertical_scrollbar(&within.scroll)
}

pub(super) fn nothing_found() -> impl IntoElement {
    look::nothing_to_show("No settings match").id("settings-nothing-found")
}
