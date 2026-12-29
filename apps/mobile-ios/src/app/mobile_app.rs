use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use client_core::this_device::Preferences;
use client_dial::PairedHub;
use client_ui::CommandHandle;
use gpui_kit::component::input::InputState;
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, Subscription, Task, Window, WindowOptions, div,
};
use protocol::model::{HubKey, ProjectId, WorkspaceId};
use tokio::runtime::Handle;

use super::asking::Asking;
use super::open::Open;
use super::search::Search;
use super::workspace_menu::Renaming;
use super::{Pairing, Panel};
use crate::hub_link::{self, ConnectTo, HubLink};
use crate::paired_hubs::PairedHubs;
use crate::settings::{self, Settings};
use crate::vault::Vault;

/// A suspended app's connection may have gone without a word, but a glance at another app shouldn't drop a working
/// one.
const AWAY_BEFORE_RECONNECT: Duration = Duration::from_secs(20);

/// The phone supplies its runtime handle, saved state and incoming links when it opens the window.
pub struct Startup {
    pub runtime: Handle,
    pub vault: Arc<dyn Vault>,
    pub hubs: PairedHubs,
    pub preferences: Preferences,
    pub links: flume::Receiver<String>,
}

/// Call after `gpui_kit::init`. On a phone the window fills the screen whatever `options` asks. The task ends once
/// it's open.
pub fn open_window(
    startup: Startup,
    settings: Settings,
    options: WindowOptions,
    cx: &mut App,
) -> Task<anyhow::Result<(AnyWindowHandle, Entity<MobileApp>)>> {
    settings::hold(settings, cx);
    let connect = hub_link::over_the_network(startup.runtime.clone(), startup.vault.clone());
    open(startup, connect, options, cx)
}

#[cfg(feature = "testing")]
pub fn open_window_connecting(
    startup: Startup,
    connect: impl Fn(&PairedHub, client_core::Introduction) -> client_core::Result<client_core::Connection>
    + Send
    + Sync
    + 'static,
    options: WindowOptions,
    cx: &mut App,
) -> Task<anyhow::Result<(AnyWindowHandle, Entity<MobileApp>)>> {
    settings::hold(Settings::in_memory(), cx);
    let connect: ConnectTo = Arc::new(move |hub, _, introduction| connect(hub, introduction));
    open(startup, connect, options, cx)
}

fn open(
    startup: Startup,
    connect: ConnectTo,
    options: WindowOptions,
    cx: &mut App,
) -> Task<anyhow::Result<(AnyWindowHandle, Entity<MobileApp>)>> {
    look::apply(look::Combination::PHONE, cx);
    gpui_kit::open_window(options, cx, move |window, cx| {
        look::Combination::give_the_apps_to(window, cx);
        cx.new(|cx| MobileApp::new(startup, connect, window, cx))
    })
}

pub(super) struct Followed {
    pub(super) link: Entity<HubLink>,
    pub(super) models: client_ui::FollowedModels,
    pub(super) reopens: bool,
    pub(super) recent: Vec<WorkspaceId>,
    /// The last one asked for, which may be done.
    pub(super) creating: Option<Creating>,
    pub(super) asking: Option<Asking>,
    pub(super) renaming: Option<Renaming>,
    /// Where the next workspace runs, which `None` leaves to its project.
    pub(super) runs_on: Option<protocol::model::ProviderName>,
    /// Its workspaces whose new title is on its way, which aren't asked for another meanwhile.
    pub(super) retitling: HashMap<WorkspaceId, CommandHandle>,
    pub(super) archiving: HashMap<WorkspaceId, CommandHandle>,
    _events: Subscription,
}

pub(super) struct Creating {
    pub(super) project: ProjectId,
    pub(super) repository: Option<protocol::model::RepositoryId>,
    pub(super) command: CommandHandle,
}

pub struct MobileApp {
    pub(super) runtime: Handle,
    pub(super) vault: Arc<dyn Vault>,
    pub(super) pairings: client_endpoint::Pairings,
    pub(super) preferences: Preferences,
    pub(super) connect: ConnectTo,
    pub(super) hubs: PairedHubs,
    /// Each hub shown since the app started, which stays connected while another shows, as on the desktop, so what was
    /// asked of it and what's typed for it are kept.
    pub(super) followed: HashMap<HubKey, Followed>,
    pub(super) open: Open,
    pub(super) pairing: Pairing,
    pub(super) search: Search,
    pub(super) link_input: Entity<InputState>,
    pub(super) error: Option<SharedString>,
    /// By the wall clock, since an `Instant` on Apple's platforms stops while the phone sleeps.
    left_at: Option<SystemTime>,
    _performance: Subscription,
    _activation: Subscription,
    _visibility: Subscription,
    _redraw: [Subscription; 6],
    _links: Task<()>,
}

impl MobileApp {
    fn new(startup: Startup, connect: ConnectTo, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let Startup { runtime, vault, hubs, preferences, links } = startup;
        let link_input = cx.new(|cx| InputState::new(window, cx).placeholder("Pairing link"));
        let opened = cx.spawn_in(window, async move |this, cx| {
            while let Ok(url) = links.recv_async().await {
                if this.update_in(cx, |app, window, cx| app.pair(&url, window, cx)).is_err() {
                    return;
                }
            }
        });
        let activation = cx.observe_window_activation(window, Self::activation);
        // Not whether it's active, which it also stops being under Control Center, or iOS asking for the microphone.
        let visibility = cx.observe_window_visibility(window, |app: &mut Self, visibility, _, cx| {
            crate::dictating::in_front(visibility.is_visible(), cx);
            app.say_in_use(visibility.is_visible(), cx);
        });
        let [model, progress, waiting] = crate::dictating::redraw(cx);
        let recordings =
            client_ui::recordings::observe(cx, |app: &Self| matches!(app.open.panel, Some(Panel::Settings)));
        let deleting = cx.observe_global::<crate::recordings::Deletion>(|_, cx| cx.notify());
        let redraw = [settings::redraw(cx), model, progress, waiting, recordings, deleting];
        let mut app = MobileApp {
            runtime,
            vault,
            pairings: client_endpoint::Pairings::default(),
            preferences,
            connect,
            hubs,
            followed: HashMap::new(),
            open: Open::default(),
            pairing: Pairing::Idle,
            link_input,
            search: Search::new(window, cx),
            error: None,
            left_at: None,
            _performance: window.on_multi_finger_tap(4, 2, |window, _| client_ui::performance::toggle(window)),
            _activation: activation,
            _visibility: visibility,
            _redraw: redraw,
            _links: opened,
        };
        if let Some(hub) = app.hubs.shown().cloned() {
            app.follow(hub, window, cx);
        }
        app
    }

    /// Follows `hub` on a new connection, in place of any it had, and shows it.
    pub(super) fn follow(&mut self, hub: PairedHub, window: &mut Window, cx: &mut Context<Self>) {
        let key = hub.hub_key.clone();
        let connect = self.connect.clone();
        let pairing = self.pairings.current(&key);
        let link = cx.new(|cx| HubLink::new(hub, pairing, connect, cx));
        let linked = link.read(cx).hub().clone();
        let models = client_ui::FollowedModels::new(&linked, cx);
        let this_hub = key.clone();
        let events = cx.observe_in(&link, window, move |app, link, window, cx| {
            // One in the background has nothing on the screen.
            if !app.shows(&this_hub) {
                return;
            }
            let (records, hub_here) = (link.read(cx).snapshot(), link.read(cx).is_ready());
            if let (Some(open), Some(records)) = (&app.open.chat, records) {
                if records.workspace_missing(open.chat.read(cx).workspace()) {
                    app.open.chat = None;
                    app.left_on(None);
                } else {
                    open.chat.update(cx, |chat, cx| {
                        chat.set_hub_here(hub_here, cx);
                        chat.records_changed(&records, cx);
                    });
                }
            }
            app.reopen(window, cx);
            cx.notify();
        });
        let followed = Followed {
            link,
            models,
            reopens: true,
            recent: Vec::new(),
            creating: None,
            asking: None,
            renaming: None,
            runs_on: None,
            retitling: HashMap::new(),
            archiving: HashMap::new(),
            _events: events,
        };
        self.followed.insert(key, followed);
        self.cancel_search(window, cx);
        self.open = Open::default();
        cx.notify();
    }

    fn activation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = &self.open.chat {
            let in_front = window.is_window_active();
            open.chat.update(cx, |chat, cx| chat.set_app_in_front(in_front, cx));
        }
        if !window.is_window_active() {
            self.left_at = Some(SystemTime::now());
            for followed in self.followed.values() {
                followed.link.read(cx).keep_drafts_now();
            }
            return;
        }
        // A clock set back counts as away, since how long isn't known.
        let away =
            self.left_at.take().is_some_and(|left| !left.elapsed().is_ok_and(|away| away < AWAY_BEFORE_RECONNECT));
        if away {
            for followed in self.followed.values() {
                followed.link.update(cx, HubLink::connect_now);
            }
        }
    }

    /// While it's on screen, since a hub that updates itself waits until nobody could be working in the app. Off
    /// screen, iOS soon suspends it, which may be before this is sent, so the hub hears it then only once the
    /// connection goes.
    fn say_in_use(&self, on_screen: bool, cx: &App) {
        for followed in self.followed.values() {
            followed.link.read(cx).hub().set_in_use(on_screen);
        }
    }

    pub(super) fn hub(&self, cx: &App) -> Option<client_core::Hub> {
        self.link().map(|link| link.read(cx).hub().clone())
    }

    /// The hub, only while its connection has caught up, which is when the phone asks it anything.
    pub(super) fn ready_hub(&self, cx: &App) -> Option<client_core::Hub> {
        self.link().filter(|link| link.read(cx).is_ready()).map(|link| link.read(cx).hub().clone())
    }

    pub(super) fn say(&mut self, error: String, cx: &mut Context<Self>) {
        self.error = Some(error.into());
        cx.notify();
    }

    pub(super) fn show_panel(&mut self, panel: Option<Panel>, cx: &mut Context<Self>) {
        self.open.panel = panel;
        self.error = None;
        cx.notify();
    }

    #[cfg(feature = "testing")]
    pub fn commands_finished(&self, cx: &App) -> Option<flume::Receiver<()>> {
        self.hub(cx).map(|hub| hub.commands().finished())
    }

    #[cfg(feature = "testing")]
    pub fn unsaid_references(&self, cx: &App) -> Vec<String> {
        let Some(feed) = self.ready_hub(cx).and_then(|hub| hub.records()).filter(client_core::RecordsFeed::connected)
        else {
            return Vec::new();
        };
        feed.chips().unsaid(&feed.snapshot())
    }

    #[cfg(feature = "testing")]
    pub fn has_catalog(&self) -> bool {
        self.followed().is_some_and(|followed| followed.models.catalog().ok().flatten().is_some())
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn is_connected(&self, cx: &App) -> bool {
        self.link().is_some_and(|link| link.read(cx).is_ready())
    }

    #[cfg(feature = "testing")]
    pub fn shows_hub_updating(&self, cx: &App) -> bool {
        self.link().is_some_and(|link| matches!(link.read(cx).state(), hub_link::LinkState::Updating { .. }))
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn link_state(&self, cx: &App) -> String {
        match self.link() {
            Some(link) => format!("{:?}", link.read(cx).state()),
            None => "none, since the phone follows no hub".to_string(),
        }
    }

    pub fn connect_again(&mut self, cx: &mut Context<Self>) {
        if let Some(link) = self.link() {
            link.update(cx, HubLink::connect_now);
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn chat_title(&self, cx: &App) -> Option<String> {
        self.open.chat.as_ref().map(|open| open.chat.read(cx).title().to_string())
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn transcript(&self, cx: &App) -> Option<Entity<client_transcript::Transcript>> {
        self.open.chat.as_ref().and_then(|open| open.chat.read(cx).transcript())
    }

    #[cfg(feature = "testing")]
    pub fn chat_shown(&self, cx: &App) -> Option<protocol::model::ChatId> {
        self.open.chat.as_ref().and_then(|open| open.chat.read(cx).chat().cloned())
    }

    #[cfg(feature = "testing")]
    pub fn shown_record(&self, cx: &App) -> Option<client_core::SelectedChat> {
        self.open.chat.as_ref()?.chat.read(cx).shown_record().cloned()
    }

    #[cfg(feature = "testing")]
    pub fn chat_says(&self, cx: &App) -> Option<String> {
        self.open.chat.as_ref().and_then(|open| open.chat.read(cx).said())
    }

    #[cfg(feature = "testing")]
    pub fn typed(&self, cx: &App) -> Option<String> {
        self.open.chat.as_ref().map(|open| open.chat.read(cx).typed(cx))
    }

    #[cfg(feature = "testing")]
    pub fn subagent_transcript(&self, cx: &App) -> Option<Entity<client_transcript::Transcript>> {
        self.open.chat.as_ref().and_then(|open| open.chat.read(cx).subagent_transcript())
    }
}

impl Render for MobileApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = look::colors(cx);
        let (pane, text) = (colors.pane, colors.text);
        // A link opened while paired is followed on the pairing screen, over whatever's open.
        let pairing = !matches!(self.pairing, Pairing::Idle);
        self.finish_dismissal(cx);
        let screen: AnyElement = match self.followed() {
            Some(followed) if !pairing => match self.open.panel {
                None => self.navigation(followed, window, cx),
                Some(Panel::Hub) => self.hub_screen(followed, window, cx),
                Some(Panel::NewWorkspace) => self.new_workspace_screen(followed, window, cx),
                Some(Panel::Pairing) => self.pairing_screen(window, cx),
                Some(Panel::Settings) => Self::settings_screen(window, cx),
            },
            Some(_) | None => self.pairing_screen(window, cx),
        };
        let over = [self.asking_sheet(window, cx), self.renaming_sheet(window, cx), Self::voice_sheet(window, cx)];
        let location = client_ui::performance::Location::Phone {
            insets: crate::safe_area::insets(window, cx),
            chat: self.open.chat.is_some(),
        };
        let hub = self.hub(cx);
        let target = hub.as_ref().zip(self.hubs.shown()).map(|(hub, paired)| {
            let destination =
                client_ui::performance::Destination::Paired { name: &paired.hub_name, relay: paired.relay.is_some() };
            (hub, destination)
        });
        let stats = client_ui::performance::panel(target, location, window, cx);
        let sheets = over.into_iter().flatten().map(|sheet| {
            // Block swipes from the edge too, outside the sheet's controls.
            crate::safe_area::screen(window, cx)
                .absolute()
                .inset_0()
                .occlude()
                .child(div().relative().size_full().child(sheet))
        });
        div().relative().size_full().bg(pane).text_color(text).child(screen).children(stats).children(sheets)
    }
}
