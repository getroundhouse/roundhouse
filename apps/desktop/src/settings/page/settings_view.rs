use std::rc::Rc;

use client_core::records::Snapshot;
use client_core::{Hub, RecordsFeed};
use client_ui::StatusBox;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::ScrollBounce;
use gpui_kit::component::input::InputState;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{IconName, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, ClickEvent, Entity, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    RenderOnce, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window,
    div,
};

use super::panel::OpenPanel;
use super::{agents, general, git, layout, notifications, permissions, providers, rows, sidebar, voice};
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

type Back = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// `width` is how wide the sidebar it stands in for is, whether or not that's showing. `chosen` is kept by the app
/// while Settings shows, and `None` is the first page.
pub(crate) fn page(
    focus: &FocusHandle,
    width: Pixels,
    back: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    hub: OfHub,
    chosen: Entity<Option<PageId>>,
) -> SettingsView {
    SettingsView {
        focus: focus.clone(),
        width,
        back: Rc::new(back),
        hub,
        chosen,
        switcher: None,
        hub_name: String::new(),
    }
}

#[derive(IntoElement)]
pub(crate) struct SettingsView {
    switcher: Option<AnyElement>,
    hub_name: String,
    pub(super) focus: FocusHandle,
    pub(super) width: Pixels,
    pub(super) back: Back,
    pub(super) hub: OfHub,
    pub(super) chosen: Entity<Option<PageId>>,
}

impl SettingsView {
    pub(crate) fn on_hub(mut self, switcher: AnyElement, name: String) -> Self {
        self.switcher = Some(switcher);
        self.hub_name = name;
        self
    }
}

impl RenderOnce for SettingsView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // Kept only while Settings shows, so it opens with nothing typed.
        let search = window.use_keyed_state("settings-search", cx, |window, cx| {
            InputState::new(window, cx).placeholder(super::sidebar::SEARCH_SAYS)
        });
        let chosen = self.chosen;
        let scroll = window.use_keyed_state("settings-scroll", cx, |_, _| ScrollHandle::new()).read(cx).clone();
        let sections = found(sections(&self.hub, chosen.read(cx).as_ref()), &search.read(cx).value());
        let shown = shown(&sections, chosen.read(cx).clone());
        let second = shown.and_then(|page| sidebar::secondary(&sections, page, &chosen, window, cx));
        let mut width = window.viewport_size().width - self.width - PAGE_INSET.size() * 2.0;
        if second.is_some() {
            width -= sidebar::SECONDARY_WIDTH;
        }
        let browsing = shown.is_some_and(|page| matches!(page.id, PageId::Providers | PageId::Machines(_)));
        let key = format!("hub-provider-{}-{browsing}", chosen.entity_id());
        let provider = window.use_keyed_state(key, cx, |_, _| None);
        let within = Within {
            hub_name: self.hub_name.clone(),
            chosen: chosen.clone(),
            provider,
            search: search.clone(),
            width,
            focus: self.focus.clone(),
            scroll,
            open_panel: OpenPanel::default(),
        };
        let shown_page = match shown {
            Some(page) => settings_page(page, &within, window, cx).into_any_element(),
            None => nothing_found().into_any_element(),
        };
        let shown_id = shown.map(|page| &page.id);
        let scope = sidebar::Scope { width: self.width, switcher: self.switcher, name: self.hub_name };
        let sidebar = sidebar::sidebar(&search, &sections, shown_id, &chosen, scope, window, cx);
        let (find, open_panel) = (search.clone(), within.open_panel.clone());
        div()
            .id("settings")
            .key_context(KEY_CONTEXT)
            // With what's typed selected, as a search field does, so what's typed next takes its place.
            .on_action(move |_: &FindSetting, window, cx| {
                find.update(cx, |search, cx| {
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
            .child(sidebar)
            .children(second)
            .child(div().flex_1().min_w_0().h_full().child(shown_page))
            .child(way_back(self.width, self.back, window))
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
    Git,
    Providers,
    ToolServers(protocol::model::ProjectId),
    ProjectGeneral(protocol::model::ProjectId),
    Repositories(protocol::model::ProjectId),
    Machines(protocol::model::ProjectId),
}

impl PageId {
    pub(super) fn row_id(&self) -> SharedString {
        match self {
            PageId::ProjectGeneral(id) | PageId::Repositories(id) | PageId::Machines(id) | PageId::ToolServers(id) => {
                return format!("settings-page-project-{id}").into();
            }
            PageId::ArchivedProjects => "settings-archived-projects",
            PageId::HubGeneral => "settings-page-hub-general",
            PageId::General => "settings-page-general",
            PageId::Voice => "settings-page-voice",
            PageId::Notifications => "settings-page-notifications",
            PageId::Permissions => "settings-page-permissions",
            PageId::Agents => "settings-page-agents",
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
    pub(super) hub_name: String,
    pub(super) chosen: Entity<Option<PageId>>,
    pub(super) provider: Entity<Option<protocol::model::ProviderName>>,
    pub(super) search: Entity<InputState>,
    pub(super) width: Pixels,
    pub(super) focus: FocusHandle,
    pub(super) scroll: ScrollHandle,
    pub(super) open_panel: OpenPanel,
}

impl Within {
    pub(super) fn hub_link(&self, id: &'static str, name: Option<protocol::model::ProviderName>) -> look::Button {
        let within = self.clone();
        let label = if name.is_some() { "Edit provider on hub" } else { "Manage providers on hub" };
        look::button(id, look::ButtonKind::Quiet, look::ControlSize::Regular, label)
            .icon(Lucide::Server)
            .on_click(move |_, window, cx| within.open_provider(name.clone(), window, cx))
    }

    fn open_provider(&self, name: Option<protocol::model::ProviderName>, window: &mut Window, cx: &mut App) {
        self.search.update(cx, |input, cx| input.set_value("", window, cx));
        self.provider.update(cx, |target, cx| {
            *target = name;
            cx.notify();
        });
        self.chosen.update(cx, |target, cx| {
            *target = Some(PageId::Providers);
            cx.notify();
        });
    }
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

pub(super) fn sections(hub: &OfHub, chosen: Option<&PageId>) -> Vec<Section> {
    let mut pages = vec![general::app(), voice::page(), notifications::page()];
    pages.extend(permissions::page());
    let mut sections = vec![Section { heading: "This device", pages }];
    let pages = vec![general::hub(hub), agents::page(hub), git::page(hub), providers::page(hub)];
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
    chosen.and_then(|id| pages().find(|page| page.id == id)).or_else(|| pages().next())
}

/// Muted, since it's not what Settings is for. A press on it is the button's, so it doesn't move the window.
fn way_back(width: Pixels, back: Back, window: &Window) -> impl IntoElement {
    div()
        .absolute()
        .top_0()
        .left_0()
        .w(width)
        .h(TOP_STRIP.height(window))
        .flex()
        .items_center()
        .justify_end()
        .pr(look::Space::Medium)
        .child(
            look::button("settings-back", look::ButtonKind::Quiet, look::ControlSize::Regular, "Back")
                .icon(IconName::ArrowLeft)
                .on_click(move |event, window, cx| back(event, window, cx)),
        )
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

fn nothing_found() -> impl IntoElement {
    look::nothing_to_show("No settings match").id("settings-nothing-found")
}
