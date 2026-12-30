use std::rc::Rc;
use std::time::Duration;

use client_core::records::Snapshot;
use client_core::{Hub, RecordsFeed};
use gpui_kit::base::ScrollBounce;
use gpui_kit::component::input::InputState;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::v_flex;
use gpui_kit::{
    AnyElement, App, ClickEvent, Entity, EntityId, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, RenderOnce, ScrollHandle, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window, div,
};
use protocol::client::account_limits::AccountLimitsClient;
use protocol::client::agent_catalog::AgentCatalogClient;
use protocol::client::aws::AwsClient;
use protocol::client::github_accounts::GithubLoginsClient;
use protocol::client::hub::HubClient;
use protocol::client::machines::MachinesClient;
use protocol::client::projects::ProjectsClient;
use protocol::client::providers::ProvidersClient;
use protocol::client::system_permissions::SystemPermissions;
use protocol::client::updates::HubUpdatesClient;

use super::navigation::Navigation;
use super::pages::{Body, Page, PageId, Section, found, shown};
use super::panel::OpenPanel;
use super::{
    agents, general, git, hub_lists, hub_permissions, layout, notifications, permissions, providers, roundhouse_link,
    rows, sidebar, updates, voice,
};
use crate::app::TOP_STRIP;
use crate::app::hubs::in_use;
use crate::tool_sign_in::ToolSigningIn;
use crate::{CloseSettingsPanel, FindSetting};

pub(crate) const KEY_CONTEXT: &str = "Settings";

pub(crate) const FIND_KEY: &str = "secondary-f";

pub(crate) struct OfHub {
    pub(crate) releases: updates::Releases,
    pub(crate) opened: super::machines::Opened,
    pub(crate) manage: super::project::Manage,
    /// Kept while the hub is out of reach, and empty until they've arrived.
    pub(crate) records: Snapshot,
    /// `None` while there's no hub to ask.
    pub(crate) asking: Option<Asking>,
    pub(crate) tool_sign_in: Entity<ToolSigningIn>,
}

/// For pages still using the Client 6 records feed. Pass generated clients to new controls.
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

    fn agents_may(&self, switches: Option<&hub_lists::Switches>, window: &mut Window, cx: &mut App) -> Option<Page> {
        let said = hub_permissions::follow(&self.linked.client(), self.chosen.entity_id(), window, cx)?;
        let on_hub = hub_permissions::OnHub {
            another_mac: (!self.here).then_some(self.hub_name.as_str()),
            can_stop: crate::app::can_stop_local_hub(cx),
            computer_use: switches.is_some_and(|switches| switches.computer_use),
        };
        match said {
            SystemPermissions::MacOs(said) => Some(hub_permissions::of_a_mac(said, &on_hub)),
            SystemPermissions::Unknown => None,
        }
    }

    fn sections(&self, chosen: Option<&PageId>, window: &mut Window, cx: &mut App) -> Vec<Section> {
        let settings = self.chosen.entity_id();
        let switches = hub_lists::switches(&self.linked.client(), settings, window, cx);
        let agents_may = self.agents_may(switches.as_ref(), window, cx);
        let on_it = matches!(chosen, Some(PageId::RoundhouseLink | PageId::Credentials(_)));
        let api = self.linked.client();
        let address = roundhouse_link::follow(&api, switches.as_ref(), settings, on_it, window, cx);
        sections(&self.hub, chosen, switches, agents_may, address.as_ref())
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
        let search = search_field(window, cx);
        let scroll = window.use_keyed_state("settings-scroll", cx, |_, _| ScrollHandle::new()).read(cx).clone();
        let chosen = self.chosen.read(cx).clone();
        let sections = found(self.sections(chosen.as_ref(), window, cx), &search.read(cx).value());
        let shown = shown(&sections, chosen);
        read_permissions_while_shown(self.chosen.entity_id(), shown.map(|page| &page.id), &self.linked, window, cx);
        let navigation = Navigation::new(&self, shown, &search, window, cx);
        let second = shown.and_then(|page| sidebar::secondary(&sections, page, &navigation, window, cx));
        let provider = self.provider_selection(shown, window, cx);
        let open_panel = OpenPanel::default();
        let page = navigation.layout.page.map(|width| {
            let within = Within {
                providers: self.linked.client(),
                machines: self.linked.client(),
                catalog: self.linked.client(),
                chat_controls: self.linked.client(),
                limits: self.linked.client(),
                github_logins: self.linked.client(),
                updates: self.linked.client(),
                projects: self.linked.client(),
                aws: self.linked.client(),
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
            .on_action(find_setting(navigation, search))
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

/// Kept only while Settings shows, so it opens with nothing typed.
fn search_field(window: &mut Window, cx: &mut App) -> Entity<InputState> {
    window.use_keyed_state("settings-search", cx, |window, cx| {
        InputState::new(window, cx).placeholder(sidebar::SEARCH_SAYS)
    })
}

fn find_setting(navigation: Navigation, search: Entity<InputState>) -> impl Fn(&FindSetting, &mut Window, &mut App) {
    move |_: &FindSetting, window, cx| {
        navigation.show_all(cx);
        search.update(cx, |search, cx| {
            search.focus(window, cx);
            search.select_all(window, cx);
        });
    }
}

/// Takes focus only below the strip along the top, since taking focus marks a press as taken, and a press on the strip
/// has to reach the window to move it.
fn takes_focus(focus: &FocusHandle, window: &Window) -> impl IntoElement {
    div().absolute().top(TOP_STRIP.height(window)).left_0().right_0().bottom_0().track_focus(focus)
}

const PAGE_INSET: look::Space = look::Space::XXLarge;

#[derive(Clone)]
pub(super) struct Within {
    pub(super) providers: ProvidersClient,
    pub(super) machines: MachinesClient,
    pub(super) catalog: AgentCatalogClient,
    pub(super) chat_controls: protocol::client::chat_controls::ChatControlsClient,
    pub(super) limits: AccountLimitsClient,
    pub(super) github_logins: GithubLoginsClient,
    pub(super) updates: HubUpdatesClient,
    pub(super) projects: ProjectsClient,
    pub(super) aws: AwsClient,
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

pub(super) fn sections(
    hub: &OfHub,
    chosen: Option<&PageId>,
    switches: Option<hub_lists::Switches>,
    agents_may: Option<Page>,
    address: Option<&roundhouse_link::PublicAddress>,
) -> Vec<Section> {
    let mut pages = vec![general::app(), voice::page(), notifications::page(), super::computer_access::page()];
    pages.extend(permissions::page());
    pages.push(updates::app(&hub.releases));
    let mut sections = vec![Section { heading: "This device", pages }];
    let updates = updates::hub(&hub.releases, switches.as_ref().and_then(|s| s.updates.clone()));
    let mut pages = vec![
        general::hub(hub.asking.is_some(), switches.as_ref()),
        agents::page(hub, switches.as_ref()),
        super::models::page(hub),
        git::page(hub),
        providers::page(
            hub,
            switches.as_ref().and_then(|s| s.local_github.clone()),
            switches.and_then(|s| s.local_aws),
        ),
    ];
    pages.extend(agents_may);
    pages.extend(updates);
    pages.extend(address.cloned().map(roundhouse_link::page));
    sections.push(Section { heading: "Hub settings", pages });
    let mut pages = super::project::pages(hub, address);
    pages.extend(super::archive::page(hub, chosen));
    if !pages.is_empty() {
        sections.push(Section { heading: "Projects", pages });
    }
    sections
}

/// Short, since someone who has just allowed one waits for its row to say so.
const PERMISSIONS_AGAIN: Duration = Duration::from_secs(3);

/// At once and then again for as long as either page of them shows, including one reached by searching Settings. What
/// someone allows in System Settings, here or on the hub's Mac, needn't bring this window in front.
fn read_permissions_while_shown(
    settings: EntityId,
    shown: Option<&PageId>,
    hub: &Hub,
    window: &mut Window,
    cx: &mut App,
) {
    let on_the_hubs = shown == Some(&PageId::HubPermissions);
    if on_the_hubs || shown == Some(&PageId::Permissions) {
        let hub = hub.clone();
        window.use_keyed_state(format!("permissions-read-{settings}-{on_the_hubs}"), cx, |_, cx| {
            cx.spawn(async move |_, cx| {
                loop {
                    cx.update(|cx| {
                        if in_use(cx) {
                            crate::permissions::read(cx);
                            if on_the_hubs {
                                // What it finds comes to whoever follows them.
                                drop(hub.send(|api: HubClient| api.refresh_system_permissions()));
                            }
                        }
                    });
                    cx.background_executor().timer(PERMISSIONS_AGAIN).await;
                }
            })
        });
    }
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
        Body::Settings { about, settings } => on_it.child(
            layout::page(layout::FORM)
                .gap(if about.is_some() { look::Space::Medium } else { look::Space::Small })
                .child(layout::introduced(page.name.clone(), about.clone(), window, cx))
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
