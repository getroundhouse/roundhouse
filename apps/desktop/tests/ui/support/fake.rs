#![cfg(test)]

use std::path::{Path, PathBuf};

use desktop::app::HubSource;
use desktop::checkout::Checkout;
use gpui_kit::{AppContext as _, TestAppContext};
use local_hub::Daemon;
use local_hub::service::{Definition, Manager};
use protocol::event::{EventBody, SessionEvent};
use protocol::model::{Seq, SessionId, SessionStatus};
use tempfile::TempDir;
use test_hub::{TestHub, WireRules, World};

use super::Ui;

pub(crate) struct FakeHub {
    test_hub: TestHub,
    _dir: TempDir,
    hub: HubSource,
}

impl FakeHub {
    pub(crate) fn holding(world: World) -> Self {
        let dir = tempfile::Builder::new().prefix("test-hub-").tempdir().unwrap();
        let hub = hub_source(dir.path());
        std::fs::create_dir_all(&hub.paths.data_dir).unwrap();
        let test_hub = TestHub::start(world);
        let hub = hub.with_direct(test_hub.connector());
        Self { test_hub, _dir: dir, hub }
    }

    pub(crate) fn settings_file(&self) -> PathBuf {
        self.hub.paths.data_dir.join("settings.json")
    }

    pub(crate) fn source(&self) -> &HubSource {
        &self.hub
    }

    pub(crate) fn wire(&self) -> &WireRules {
        self.test_hub.wire()
    }

    pub(crate) fn test_hub(&self) -> &TestHub {
        &self.test_hub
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
    let mut source = HubSource::local(paths, daemon, protocol::Build::UNSTAMPED);
    source.build_number = Some(test_hub::BUILD_NUMBER);
    source.build_version = test_hub::BUILD;
    source
}

impl<'a> Ui<'a> {
    /// Opens the app on `fake` as a stamped build, so with no checkout.
    pub(crate) fn open_on(cx: &'a mut TestAppContext, fake: &FakeHub) -> Self {
        Self::open_on_from(cx, fake, None)
    }

    pub(crate) fn open_on_from(cx: &'a mut TestAppContext, fake: &FakeHub, checkout: Option<Checkout>) -> Self {
        let mut ui = Self::open_window(cx, fake.hub.clone(), checkout);
        // So a login that ends a month on, or a chat used today, is so whatever day the test runs.
        ui.cx.update(|cx| look::hold_still(test_hub::NOW_MS, cx));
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
