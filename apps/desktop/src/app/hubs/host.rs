//! Each hub has its own view, including drafts and outstanding callbacks.

use std::collections::HashMap;

use gpui_kit::{App, AppContext as _, Context, Entity, Global, IntoElement, Render, WeakEntity, Window};
use protocol::model::HubKey;

use crate::app::settings::WindowSettings;
use crate::app::{AppView, HubSource, PairedHub, performance, quitting};
use crate::checkout::Checkout;
use crate::computer_access;
use crate::machine::Machine;

pub(crate) struct Hubs {
    local: HubSource,
    settings: WindowSettings,
    checkout: Option<Checkout>,
    pub(super) selected: Option<HubKey>,
    pub(super) views: HashMap<Option<HubKey>, Entity<AppView>>,
    intent: u64,
}

struct OpenHubs(WeakEntity<Hubs>);
impl Global for OpenHubs {}

impl Hubs {
    pub(crate) fn new(
        mut local: HubSource,
        checkout: Option<Checkout>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        quitting::new_window(cx);
        let weak = cx.weak_entity();
        cx.set_global(OpenHubs(weak));
        let pages = WindowSettings::default();
        local.device_name = Machine::of(cx).name;
        local.computer = computer_access::host(None, cx);
        let view = cx.new(|cx| AppView::new(local.clone(), checkout.clone(), pages.clone(), window, cx));
        view.update(cx, |view, cx| {
            view.visible = true;
            window.focus(&view.focus, cx);
        });
        Self::watch_background(&view, cx);
        Self::keep_saying_in_use(cx);
        let settings = crate::settings::get(cx);
        let handle = window.window_handle();
        if let Some(saved) = settings.hubs.into_iter().find(|hub| Some(&hub.hub_key) == settings.selected_hub.as_ref())
        {
            cx.defer(move |cx| {
                let initial = cx
                    .try_global::<OpenHubs>()
                    .and_then(|host| host.0.upgrade())
                    .is_some_and(|host| host.read(cx).intent == 0);
                if initial {
                    let _ = handle.update(cx, |_, window, cx| crate::app::saved_hubs::open(&saved, window, cx));
                }
            });
        }
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| connect_allowed(window, cx));
        });
        Self { local, settings: pages, checkout, selected: None, views: HashMap::from([(None, view)]), intent: 0 }
    }

    pub(crate) fn active(&self) -> Entity<AppView> {
        self.views[&self.selected].clone()
    }

    fn select(&mut self, remote: Option<PairedHub>, window: &mut Window, cx: &mut Context<Self>) {
        let key = remote.as_ref().map(|hub| hub.hub_key.clone());
        // Pairing renews authorization, not the hub's identity, so keep the view and its unsent drafts.
        if let Some(view) = self.views.get(&key) {
            view.update(cx, |view, cx| {
                let renewed = view.hub.remote != remote || !view.is_connected();
                view.hub.remote.clone_from(&remote);
                if renewed {
                    view.connect_anew(cx);
                }
            });
        }
        if key == self.selected {
            return;
        }
        look::close_every_dialog(window, cx);
        self.active().update(cx, |view, cx| {
            view.visible = false;
            if let Some(palette) = view.palette.take() {
                let _ = palette.update(cx, |p, _| p.stop_asking());
            }
            if let Some(dialog) = view.start_page() {
                dialog.update(cx, crate::new_workspace::NewWorkspacePane::closed);
            }
            view.read_on_screen(false, cx);
        });
        let view = self.view_on(remote, window, cx);
        self.selected.clone_from(&key);
        crate::settings::change(cx, |settings| settings.selected_hub = key);
        view.update(cx, |view, cx| {
            view.visible = true;
            view.read_on_screen(window.is_window_active(), cx);
            view.present_pending(window, cx);
            view.focus_what_shows(window, cx);
            view.menus_say = None;
            view.keep_menus_current(window, cx);
            quitting::ask_first(window, cx);
        });
        self.say_in_use(cx);
        cx.notify();
    }

    /// The hub's view, made if this is the first time it's needed.
    fn view_on(&mut self, remote: Option<PairedHub>, window: &mut Window, cx: &mut Context<Self>) -> Entity<AppView> {
        let key = remote.as_ref().map(|hub| hub.hub_key.clone());
        if let Some(view) = self.views.get(&key) {
            return view.clone();
        }
        let mut source = self.local.clone();
        source.computer = computer_access::host(key.as_ref(), cx);
        source.remote = remote;
        let view = cx.new(|cx| AppView::new(source, self.checkout.clone(), self.settings.clone(), window, cx));
        Self::watch_background(&view, cx);
        self.views.insert(key, view.clone());
        view
    }

    fn watch_background(view: &Entity<AppView>, cx: &mut Context<Self>) {
        cx.observe(view, |host, changed, cx| {
            let active = host.active();
            if active.entity_id() != changed.entity_id() {
                active.update(cx, |_, cx| cx.notify());
            }
        })
        .detach();
    }
}

impl Render for Hubs {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The card's tab and position belong to the window across changes of the active view.
        performance::over(self.active(), window, cx)
    }
}

/// Connects to the hubs that can use this computer, whichever is on screen, since they reach it only over the app's own
/// connection.
pub(crate) fn connect_allowed(window: &mut Window, cx: &mut App) {
    let Some(host) = cx.try_global::<OpenHubs>().and_then(|host| host.0.upgrade()) else { return };
    host.update(cx, |host, cx| {
        let settings = crate::settings::get(cx);
        for hub in settings.hubs {
            if settings.computer_access.access(Some(&hub.hub_key)).is_some() {
                host.view_on(Some(hub), window, cx);
            }
        }
    });
}

#[derive(Clone, Debug, PartialEq, gpui_kit::Action)]
#[action(namespace = roundhouse, no_json)]
pub(crate) enum SwitchHub {
    Next,
    Previous,
    At(usize),
}

pub(crate) fn switch(action: &SwitchHub, window: &mut Window, cx: &mut App) {
    let Some(host) = cx.try_global::<OpenHubs>().and_then(|host| host.0.upgrade()) else { return };
    let saved = crate::settings::get(cx).hubs;
    // The switcher lists this machine first, then the saved hubs. Only hub rows count.
    let hubs = std::iter::once(None).chain(saved.iter().map(Some)).collect::<Vec<_>>();
    let selected = host.read(cx).selected.as_ref();
    let current = hubs.iter().position(|hub| hub.map(|h| &h.hub_key) == selected);
    let index = match *action {
        SwitchHub::Next => current.map_or(0, |at| crate::app::wrapped_step(at, 1, hubs.len())),
        SwitchHub::Previous => current.map_or(0, |at| crate::app::wrapped_step(at, -1, hubs.len())),
        SwitchHub::At(index) => index,
    };
    if current != Some(index)
        && let Some(hub) = hubs.get(index)
    {
        select(hub.cloned(), window, cx);
    }
}

pub(crate) fn select(remote: Option<PairedHub>, window: &mut Window, cx: &mut App) {
    if let Some(host) = cx.try_global::<OpenHubs>().and_then(|host| host.0.upgrade()) {
        host.update(cx, |host, cx| {
            host.intent += 1;
            host.select(remote, window, cx);
        });
    }
}

/// An asynchronous credential read or pairing may select only until the next navigation choice.
pub(crate) fn begin_selection(cx: &mut App) -> Option<u64> {
    let host = cx.try_global::<OpenHubs>()?.0.upgrade()?;
    Some(host.update(cx, |host, _| {
        host.intent += 1;
        host.intent
    }))
}

pub(crate) fn selection_current(intent: Option<u64>, cx: &App) -> bool {
    cx.try_global::<OpenHubs>()
        .and_then(|host| host.0.upgrade())
        .is_some_and(|host| Some(host.read(cx).intent) == intent)
}

pub(crate) fn finish_selection(intent: Option<u64>, remote: PairedHub, window: &mut Window, cx: &mut App) {
    if selection_current(intent, cx) {
        select(Some(remote), window, cx);
    }
}

pub(crate) fn other_views(current: gpui_kit::EntityId, cx: &App) -> Vec<Entity<AppView>> {
    cx.try_global::<OpenHubs>().and_then(|host| host.0.upgrade()).map_or_else(Vec::new, |host| {
        host.read(cx).views.values().filter(|view| view.entity_id() != current).cloned().collect()
    })
}

pub(crate) fn view_of(hub: Option<&HubKey>, cx: &App) -> Option<Entity<AppView>> {
    let host = cx.try_global::<OpenHubs>()?.0.upgrade()?;
    host.read(cx).views.get(&hub.cloned()).cloned()
}

pub(crate) fn local_view(cx: &App) -> Option<Entity<AppView>> {
    view_of(None, cx)
}

pub(crate) fn shown_view(cx: &App) -> Option<Entity<AppView>> {
    let host = cx.try_global::<OpenHubs>()?.0.upgrade()?;
    Some(host.read(cx).active())
}
