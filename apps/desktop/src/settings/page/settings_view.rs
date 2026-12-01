use super::panel::OpenPanel;
use super::{agents, general, git, notifications, permissions, providers, rows, sidebar, tool_servers, voice};
use crate::app::TOP_STRIP;
use crate::tool_sign_in::ToolSigningIn;
use crate::{CloseSettingsPanel, FindSetting};
use client_core::records::Snapshot;
use client_core::{Hub, RecordsFeed};
use client_ui::StatusBox;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::ScrollBounce;
use gpui_kit::component::input::InputState;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{IconName, v_flex};
use gpui_kit::{
    AnyElement, App, ClickEvent, Entity, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    RenderOnce, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window,
    div,
};
use look::Typeset as _;
use std::rc::Rc;

/// The key context Settings' own keys are bound in.
pub(crate) const KEY_CONTEXT: &str = "Settings";

/// The key that puts the cursor in the search, which the search shows at its right end.
pub(crate) const FIND_KEY: &str = "secondary-f";

/// What Settings shows of the hub, and the hub to ask for a change.
pub(crate) struct OfHub {
    /// What's shown of the hub's records, as of the last change to them: its own settings, its accounts, and what it
    /// says of its agents. Kept while the hub is out of reach, and empty until they've arrived.
    pub(crate) records: Snapshot,
    /// `None` while there's no hub to ask.
    pub(crate) asking: Option<Asking>,
    /// Signing in to one of its MCP servers.
    pub(crate) tool_sign_in: Entity<ToolSigningIn>,
}

/// The hub to ask, and client-core's copy of its records, which has taken in the record an answer carries by the time
/// the answer comes, so what's read of it then needn't wait for the hub to say the same.
#[derive(Clone)]
pub(crate) struct Asking {
    pub(crate) hub: Hub,
    pub(crate) feed: RecordsFeed,
}

/// What goes back from Settings to where the person was.
type Back = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// Settings, with `back` going back to where the person was. Keys reach it through `focus`. `width` is how wide the
/// sidebar it stands in for is, whether or not that's showing. `hub` is what it shows of the hub. `chosen` is the page
/// chosen, which the app keeps while Settings shows, so it can open Settings at a page, and `None` is the first.
pub(crate) fn page(
    focus: &FocusHandle,
    width: Pixels,
    back: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    hub: OfHub,
    chosen: Entity<Option<PageId>>,
) -> SettingsView {
    SettingsView { focus: focus.clone(), width, back: Rc::new(back), hub, chosen }
}

#[derive(IntoElement)]
pub(crate) struct SettingsView {
    pub(super) focus: FocusHandle,
    pub(super) width: Pixels,
    pub(super) back: Back,
    pub(super) hub: OfHub,
    pub(super) chosen: Entity<Option<PageId>>,
}

impl RenderOnce for SettingsView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // Kept only while Settings shows, so it opens with nothing typed.
        let search = window.use_keyed_state("settings-search", cx, |window, cx| {
            InputState::new(window, cx).placeholder(super::sidebar::SEARCH_SAYS)
        });
        let chosen = self.chosen;
        let scroll = window.use_keyed_state("settings-scroll", cx, |_, _| ScrollHandle::new()).read(cx).clone();
        let sections = found(sections(&self.hub), &search.read(cx).value());
        let shown = shown(&sections, *chosen.read(cx));
        let within = Within { focus: self.focus.clone(), scroll, open_panel: OpenPanel::default() };
        let shown_page = match shown {
            Some(page) => settings_page(page, &within, cx).into_any_element(),
            None => nothing_found().into_any_element(),
        };
        let shown_id = shown.map(|page| page.id);
        let sidebar = sidebar::sidebar(&search, &sections, shown_id, &chosen, self.width, window, cx);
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
            // Wherever the keyboard's focus is in Settings, since a panel with no field leaves it on Settings, or in the
            // search. With no panel open, Escape goes on to close Settings.
            .on_action(move |_: &CloseSettingsPanel, window, cx| {
                if !open_panel.close(window, cx) {
                    cx.propagate();
                }
            })
            .relative()
            .size_full()
            .flex()
            .child(takes_focus(&self.focus))
            .child(sidebar)
            .child(div().flex_1().min_w_0().h_full().child(shown_page))
            .child(way_back(self.width, self.back))
    }
}

/// Where keys reach Settings through `focus`, which a press on the page that nothing in it takes puts there, as it
/// takes the cursor out of the search. Under all of the page, and only below the strip along the top, since taking
/// focus marks a press as taken, and a press on the strip has to reach the window to move it, leaving focus where it
/// was.
fn takes_focus(focus: &FocusHandle) -> impl IntoElement {
    div().absolute().top(TOP_STRIP.height()).left_0().right_0().bottom_0().track_focus(focus)
}

/// Whether a setting is on, or `None` for one that can't be read or changed just now, such as a hub's while the hub
/// is out of reach.
type IsOn = Box<dyn Fn(&App) -> Option<bool>>;
/// Turns a setting on or off.
type Set = Rc<dyn Fn(bool, &mut App)>;
/// What's chosen now, as its button says it.
type Chosen = Box<dyn Fn(&App) -> SharedString>;
/// How things stand with a setting, as a box under its row, when there's something to say.
type StatusBoxOf = Box<dyn Fn(&App) -> Option<StatusBox>>;
/// Fills the menu a setting chooses from, as it opens.
type Menu = Rc<dyn Fn(look::Menu, &mut Window, &mut App) -> look::Menu>;

/// A setting, as a row on its page.
pub(super) struct Setting {
    pub(super) name: &'static str,
    pub(super) does: &'static str,
    pub(super) control: Control,
    pub(super) status_box: Option<StatusBoxOf>,
}

/// How a setting is changed.
pub(super) enum Control {
    /// It's on or off.
    Switch { is_on: IsOn, set: Set },
    /// It's one of a list, from a button that says which and opens a menu of them. `id` is the button's.
    Choice { id: &'static str, chosen: Chosen, menu: Menu },
    /// It's a system permission, which says how it stands and has the button that fixes it, as the system has it.
    Permission(crate::permissions::Permission),
}

impl Control {
    /// Ask first, On or Off, from the button `id`, as `of` reads the choice from the app's settings and `set` changes
    /// it, with the one chosen ticked.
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
    /// Whether the search is in what it's called or what it does.
    pub(super) fn matches(&self, search: &str) -> bool {
        matches(search, &[self.name, self.does])
    }
}

/// Whether `search` is in any of what's `said`, in any case. A search of nothing is in everything.
fn matches(search: &str, said: &[&str]) -> bool {
    let search = search.trim().to_lowercase();
    said.iter().any(|said| said.to_lowercase().contains(&search))
}

/// Which page, so a page is known by what it's for rather than by what it says.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum PageId {
    General,
    Voice,
    Notifications,
    Permissions,
    Agents,
    Git,
    Providers,
    ToolServers,
}

impl PageId {
    /// What its row in the sidebar is known by.
    pub(super) fn row_id(self) -> &'static str {
        match self {
            PageId::General => "settings-page-general",
            PageId::Voice => "settings-page-voice",
            PageId::Notifications => "settings-page-notifications",
            PageId::Permissions => "settings-page-permissions",
            PageId::Agents => "settings-page-agents",
            PageId::Git => "settings-page-git",
            PageId::Providers => "settings-page-providers",
            PageId::ToolServers => "settings-page-mcp",
        }
    }
}

pub(super) struct Page {
    pub(super) id: PageId,
    pub(super) name: &'static str,
    pub(super) icon: Lucide,
    pub(super) body: Body,
}

/// What a page shows under its name.
pub(super) enum Body {
    /// Settings, a row each, which a search narrows to those that match it.
    Settings(Vec<Setting>),
    /// What the page draws itself, which a search finds whole, by the page's name or by what it's `about`, since a
    /// setting's row can't show it.
    Own { about: &'static str, draw: Draw },
}

/// Draws what's on a page of its own, each time it's the page showing.
type Draw = Box<dyn Fn(&Within) -> AnyElement>;

/// What a page is drawn within: Settings' focus, where keys reach it, for something on the page that goes while it
/// has the focus to give it back to, the scroll of the page under its name, to bring something on it into sight, and
/// the panel open on it, which Escape closes.
#[derive(Clone)]
pub(super) struct Within {
    pub(super) focus: FocusHandle,
    pub(super) scroll: ScrollHandle,
    pub(super) open_panel: OpenPanel,
}

impl Page {
    /// Leaves on the page what `search` finds there, and says whether that's anything.
    pub(super) fn narrow(&mut self, search: &str) -> bool {
        match &mut self.body {
            Body::Settings(settings) => {
                settings.retain(|setting| setting.matches(search));
                !settings.is_empty()
            }
            Body::Own { about, .. } => matches(search, &[self.name, about]),
        }
    }
}

/// Pages under a heading.
pub(super) struct Section {
    pub(super) heading: &'static str,
    pub(super) pages: Vec<Page>,
}

/// Every page, under its heading.
pub(super) fn sections(hub: &OfHub) -> Vec<Section> {
    let mut pages = vec![general::page(hub)];
    pages.extend(voice::page());
    pages.push(notifications::page());
    pages.extend(permissions::page());
    pages.extend([agents::page(hub), git::page(hub), providers::page(hub), tool_servers::page(hub)]);
    vec![Section { heading: "Personal", pages }]
}

/// What a search leaves: the settings that match it, on their pages, and the pages of their own it finds, under their
/// headings. A page with nothing left on it goes, and so does a heading with no page left under it.
pub(super) fn found(mut sections: Vec<Section>, search: &str) -> Vec<Section> {
    for section in &mut sections {
        section.pages.retain_mut(|page| page.narrow(search));
    }
    sections.retain(|section| !section.pages.is_empty());
    sections
}

/// The page to show: the one chosen, unless the search has left nothing on it, and then the first the search has
/// left. What was chosen stays chosen, so it shows again once the search no longer hides it.
pub(super) fn shown(sections: &[Section], chosen: Option<PageId>) -> Option<&Page> {
    let pages = || sections.iter().flat_map(|section| &section.pages);
    chosen.and_then(|id| pages().find(|page| page.id == id)).or_else(|| pages().next())
}

/// In the strip along the top, level with the window's buttons at the other end, and muted, since it's not what
/// Settings is for. A press on it is the button's, so it doesn't move the window.
fn way_back(width: Pixels, back: Back) -> impl IntoElement {
    div()
        .absolute()
        .top_0()
        .left_0()
        .w(width)
        .h(TOP_STRIP.height())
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

/// The page's name, large, below the strip along the top, which stays clear for moving the window, and what's on it
/// under that, which scrolls once there's more than fits. It scrolls by `within`'s handle, which a page of its own can
/// bring something into sight by, so it's made of the parts of the kit's own way, which keeps its handle to itself:
/// the kit's scrollbar over it, and its bounce at the ends, on a Mac.
fn settings_page(page: &Page, within: &Within, cx: &App) -> impl IntoElement {
    let title = div()
        .flex_none()
        .px(look::Space::XXLarge)
        .pt(TOP_STRIP.height() + look::Space::XLarge.size())
        .pb(look::Space::Small)
        .typeset(look::Type::PageTitle)
        .text_color(look::colors(cx).text)
        .child(page.name);
    let on_it = v_flex().flex_none().w_full().px(look::Space::XXLarge).py(look::Space::Large);
    let on_it = match &page.body {
        Body::Settings(settings) => {
            on_it.gap(look::Space::Large).children(settings.iter().map(|setting| rows::row(setting, cx)))
        }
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
    let body = div().relative().flex_1().min_h_0().overflow_hidden().child(bounce).vertical_scrollbar(&within.scroll);
    v_flex().size_full().child(title).child(body)
}

/// What shows in place of a page when the search matches no setting.
fn nothing_found() -> impl IntoElement {
    look::nothing_to_show("No settings match").id("settings-nothing-found")
}
