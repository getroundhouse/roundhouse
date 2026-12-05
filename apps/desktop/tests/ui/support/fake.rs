#![cfg(test)]

use std::path::{Path, PathBuf};

use client_core::fake_hub::{self, Serving, World};
use desktop::app::HubSource;
use desktop::checkout::Checkout;
use gpui_kit::AppContext as _;
use gpui_kit::TestAppContext;
use local_hub::service::{Definition, Manager};
use local_hub::{Daemon, Door};
use protocol::event::{EventBody, SessionEvent};
use protocol::model::{Seq, SessionId, SessionStatus};
use protocol::paths::Paths;
use tempfile::TempDir;

use super::Ui;

pub(crate) struct FakeHub {
    _served: Served,
    _dir: TempDir,
    hub: HubSource,
}

impl FakeHub {
    pub(crate) fn holding(world: World) -> Self {
        // Under /tmp because of the socket path limit.
        let dir = tempfile::Builder::new().prefix("fake-").tempdir_in("/tmp").unwrap();
        let hub = hub_source(dir.path());
        let served = Served::at(&hub.paths, dir.path(), world);
        Self { _served: served, _dir: dir, hub }
    }

    pub(crate) fn settings_file(&self) -> PathBuf {
        self.hub.paths.data_dir.join("settings.json")
    }

    pub(crate) fn source(&self) -> &HubSource {
        &self.hub
    }
}

/// A fake hub the app reaches as it reaches a hub on this machine, through a door in front of the fake hub's socket.
pub(crate) struct Served {
    /// Closed first, so the app finds the hub gone before the fake hub stops answering.
    _door: Door,
    _serving: Serving,
}

impl Served {
    /// The fake hub's socket goes in `dir`, which has to be short, as a socket's path is limited.
    pub(crate) fn at(paths: &Paths, dir: &Path, world: World) -> Self {
        std::fs::create_dir_all(&paths.data_dir).unwrap();
        let socket = dir.join("fake-hub.sock");
        let serving = fake_hub::serve(&socket, world);
        Self { _door: Door::holding_the_lock(paths, &socket).unwrap(), _serving: serving }
    }
}

/// A daemon that doesn't exist, so the app can't start a real hub in its place. Its path is the same every run, since
/// the app shows it when it can't start one.
pub(crate) fn hub_source(dir: &Path) -> HubSource {
    let paths = protocol::paths::resolve(|name| match name {
        protocol::paths::ENV_HOME => Some(dir.join("home").to_string_lossy().into_owned()),
        protocol::paths::ENV_WORKSPACES => Some(dir.join("workspaces").to_string_lossy().into_owned()),
        _ => None,
    })
    .unwrap();
    // A service in its own directory, which a test writes there, rather than where launchd keeps one.
    let service = Definition { manager: Manager::Launchd, path: dir.join(super::SERVICE) };
    let daemon = Daemon::in_place("/nonexistent/roundhoused").with_service_defined_at(service);
    HubSource {
        remote: None,
        paths,
        daemon,
        build_number: Some(fake_hub::BUILD_NUMBER),
        build_version: fake_hub::BUILD,
        stopped: desktop::app::Stopped::default(),
    }
}

impl<'a> Ui<'a> {
    /// Opens the app on `fake` as a stamped build, so with no checkout.
    pub(crate) fn open_on(cx: &'a mut TestAppContext, fake: &FakeHub) -> Self {
        Self::open_on_from(cx, fake, None)
    }

    pub(crate) fn open_on_from(cx: &'a mut TestAppContext, fake: &FakeHub, checkout: Option<Checkout>) -> Self {
        let mut ui = Self::open_window(cx, fake.hub.clone(), checkout);
        // So a login that ends a month on, or a chat used today, is so whatever day the test runs.
        ui.cx.update(|cx| look::hold_still(fake_hub::NOW_MS, cx));
        ui.wait_to_connect();
        ui
    }
}

/// A test changes the chat's record through the world's `sessions`, of which it's the last.
pub(crate) fn one_chat(status: SessionStatus, events: Vec<EventBody>) -> (World, SessionId) {
    let mut world = World::default();
    let repo = world.repo("signals");
    let workspace = world.workspace(&repo, "ledger");
    let chat = world.chat(&workspace, status, events);
    (world, chat)
}

/// The hub goes with the test, so it's returned to be kept.
pub(crate) fn open_on_the_chat<'a>(cx: &'a mut TestAppContext, world: World, chat: &SessionId) -> (FakeHub, Ui<'a>) {
    let events: Vec<SessionEvent> = world.events_from(chat, Seq::default()).cloned().collect();
    let fake = FakeHub::holding(world);
    let mut ui = Ui::open_on(cx, &fake);
    ui.wait("the chat", |ui| ui.transcript().is_some());
    ui.activate_chat(chat);
    // Its events reach the transcript's log before the rows it draws, so a test waits for the newest it follows.
    let transcript = ui.transcript().unwrap();
    let newest = ui.cx.read_entity(&transcript, |t, _| events.iter().rev().find_map(|event| t.event_row(event)));
    if let Some(row) = newest {
        ui.wait("the chat's newest event, drawn", |ui| {
            ui.cx.read_entity(&transcript, |t, _| t.drawn_event_at(row).is_some())
        });
    }
    (fake, ui)
}
