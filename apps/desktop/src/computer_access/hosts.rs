use std::collections::HashMap;
use std::path::PathBuf;

use computer_host::{Commands, Host};
use gpui_kit::{App, BorrowAppContext as _, Global, SharedString, Window};
use process::Environment;
use protocol::model::HubKey;

struct Hosts {
    machine: Environment,
    home: PathBuf,
    /// Each lasts as long as the app does, so a command outlives the connection its hub asked over.
    by_hub: HashMap<Option<HubKey>, Host>,
    /// What this computer is called.
    name: Option<SharedString>,
}

impl Global for Hosts {}

pub fn start(machine: Environment, home: PathBuf, cx: &mut App) {
    cx.set_global(Hosts { machine, home, by_hub: HashMap::new(), name: None });
    let reading = crate::app::device_name::read_in_background(cx);
    cx.spawn(async move |cx| {
        let name = reading.await;
        cx.update(|cx| {
            cx.update_global::<Hosts, _>(|hosts, _| hosts.name = Some(name.into()));
            cx.refresh_windows();
        });
    })
    .detach();
}

pub(crate) fn this_computers_name(cx: &App) -> SharedString {
    cx.try_global::<Hosts>().and_then(|hosts| hosts.name.clone()).unwrap_or_else(|| crate::names::HERE.into())
}

/// The local hub has no key. Tests and galleries have no host unless they supply a command environment.
pub(crate) fn host(hub: Option<&HubKey>, cx: &mut App) -> Option<Host> {
    if !cx.has_global::<Hosts>() {
        return None;
    }
    let access = crate::settings::get(cx).computer_access.access(hub).cloned();
    Some(cx.update_global::<Hosts, _>(|hosts, _| {
        let made = || {
            let host = Host::new(Commands::new(hosts.machine.clone(), hosts.home.clone()));
            host.allow(access);
            host
        };
        hosts.by_hub.entry(hub.cloned()).or_insert_with(made).clone()
    }))
}

fn is_allowed(hub: Option<&HubKey>, cx: &App) -> bool {
    crate::settings::get(cx).computer_access.access(hub).is_some()
}

/// Turning a hub off stops its commands immediately.
pub(crate) fn allow(hub: Option<&HubKey>, on: bool, window: &mut Window, cx: &mut App) {
    if is_allowed(hub, cx) == on {
        return;
    }
    let access = on.then(client_core::new_access_id);
    if let Some(host) = host(hub, cx) {
        host.allow(access.clone());
    }
    crate::settings::change(cx, |settings| settings.computer_access.set(hub, access));
    if on {
        crate::app::hubs::connect_allowed(window, cx);
    }
}
