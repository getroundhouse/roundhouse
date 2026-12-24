#![cfg(test)]

use std::ops::Deref;
use std::path::PathBuf;

use client_core::this_device::{SidebarPreferences, read_json};
use client_dial::ClientRuntime;
use desktop::app::HubSource;
use desktop::checkout::Checkout;
use gpui_kit::{AppContext as _, TestAppContext};
use protocol::capability::settings::Effort;
use protocol::event::EventBody;
use protocol::model::{ModelName, Seq, SessionId, SessionStatus};
use scenes::support::hub_source;
use tempfile::TempDir;
use test_hub::TestHub;

use super::Ui;

/// The model and effort Claude starts with, as its adapter describes them.
pub(crate) const CLAUDE_STARTS_WITH: (ModelName, Effort) = (ModelName::named("opus"), Effort::Xhigh);

/// Keeps a direct test client's temporary directory and Tokio runtime alive together.
pub(crate) struct ClientDir {
    dir: TempDir,
    _runtime: ClientRuntime,
}

impl Deref for ClientDir {
    type Target = TempDir;

    fn deref(&self) -> &TempDir {
        &self.dir
    }
}

/// Allocates a temporary desktop client data directory wired directly to `hub` (useful when a test needs to write
/// `settings.json` or model files before opening the window).
pub(crate) fn direct_source(hub: &TestHub) -> (ClientDir, HubSource) {
    let (dir, source) = data_dir();
    (dir, source.with_direct(hub.connector_with_seven()))
}

// Goes at client protocol 7. Only tests explicitly exercising legacy Client 6 wire paths need this.
pub(crate) fn direct_source_six(hub: &TestHub) -> (ClientDir, HubSource) {
    let (dir, source) = data_dir();
    (dir, source.with_direct(hub.connector()))
}

/// As [`direct_source`], whose app dials `hub` as `key`, so it's on the device `key` names.
#[cfg(target_os = "macos")]
pub(crate) fn direct_source_as(hub: &TestHub, key: &str) -> (ClientDir, HubSource) {
    let (dir, source) = data_dir();
    (dir, source.with_direct(hub.connector_with_seven_as(key)))
}

/// Full adapter offers matching `apps/daemon/src/hub_role.rs`, with dynamic model sources for Claude, Codex, and
/// Antigravity.
pub(crate) fn agent_offers() -> Vec<test_hub::AgentOffer> {
    agents::descriptions()
        .into_iter()
        .filter_map(|description| {
            let models = match agents::model_source(description.kind)? {
                agents::ModelSource::Static(catalog) => test_hub::ModelSource::Static(catalog),
                agents::ModelSource::Discoverable { direct } => test_hub::ModelSource::Discoverable { direct },
            };
            Some(test_hub::AgentOffer { description, models })
        })
        .collect()
}

fn data_dir() -> (ClientDir, HubSource) {
    let dir = tempfile::Builder::new().prefix("test-hub-").tempdir().unwrap();
    let runtime = ClientRuntime::new("test-desktop-ui").unwrap();
    let source = hub_source(runtime.handle(), dir.path(), test_hub::BUILD, test_hub::BUILD_NUMBER);
    std::fs::create_dir_all(&source.paths.data_dir).unwrap();
    (ClientDir { dir, _runtime: runtime }, source)
}

impl<'a> Ui<'a> {
    #[cfg(target_os = "macos")]
    pub(crate) fn source(&self) -> &HubSource {
        &self.hub_source
    }

    pub(crate) fn settings_file(&self) -> PathBuf {
        self.hub_source.paths.data_dir.join("settings.json")
    }

    pub(crate) fn saved_sidebar(&self) -> Option<SidebarPreferences> {
        let path = self.hub_source.paths.data_dir.join("preferences.json");
        let mut saved = read_json::<serde_json::Value>(&path).unwrap()?;
        serde_json::from_value(saved["sidebars"]["this_machine"].take()).unwrap()
    }

    /// Opens the app directly on `hub` as a stamped build, with a fresh temporary client directory.
    pub(crate) fn open_on(cx: &'a mut TestAppContext, hub: &TestHub) -> Self {
        Self::open_on_from(cx, hub, None)
    }

    // Goes at client protocol 7. Only tests explicitly exercising legacy Client 6 wire paths need this.
    pub(crate) fn open_on_six(cx: &'a mut TestAppContext, hub: &TestHub) -> Self {
        let (dir, source) = direct_source_six(hub);
        let mut ui = Self::open_on_source(cx, source);
        ui.client_dir = Some(dir);
        ui
    }

    /// A Client 7 reader must work even when no provider rows or notices arrive on the control connection.
    pub(crate) fn open_with_provider_list(cx: &'a mut TestAppContext, hub: &TestHub) -> Self {
        hub.wire().omit_provider_records();
        let (dir, source) = direct_source(hub);
        let mut ui = Self::open_on_source(cx, source.with_direct(hub.connector_with_seven()));
        ui.client_dir = Some(dir);
        assert!(ui.view().records().providers().is_empty());
        ui
    }

    pub(crate) fn open_on_from(cx: &'a mut TestAppContext, hub: &TestHub, checkout: Option<Checkout>) -> Self {
        let (dir, source) = direct_source(hub);
        let mut ui = Self::open_on_source_from(cx, source, checkout);
        ui.client_dir = Some(dir);
        ui
    }

    /// Opens the app on a pre-configured direct [`HubSource`] (e.g. from [`direct_source`]).
    pub(crate) fn open_on_source(cx: &'a mut TestAppContext, source: HubSource) -> Self {
        Self::open_on_source_from(cx, source, None)
    }

    pub(crate) fn open_on_source_from(
        cx: &'a mut TestAppContext,
        source: HubSource,
        checkout: Option<Checkout>,
    ) -> Self {
        let mut ui = Self::open_window(cx, source, checkout);
        // So a login that ends a month on, or a chat used today, is so whatever day the test runs.
        ui.cx.update(|cx| look::hold_still(test_hub::NOW_MS, cx));
        ui.wait_to_connect();
        ui
    }

    /// Closes the window and opens a fresh one on the same [`HubSource`], keeping `client_dir` and hub state.
    pub(crate) fn open_again_on(&mut self) {
        self.cx.update_window(self.handle, |_, window, _| window.remove_window()).unwrap();
        let (hub, opens) = (self.hub_source.clone(), desktop::Opens::WhereItWasLeft);
        let opening = self.cx.update(|cx| desktop::open_main_window(hub, None, opens, cx));
        (self.handle, self.view) = self.cx.foreground_executor().block_test(opening).unwrap();
        self.seen_approval = Seq::default();
        self.wait_to_connect();
    }
}

/// Creates a live [`TestHub`] holding one repository (`signals`), one workspace (`ledger`), and one chat.
pub(crate) fn one_chat(status: SessionStatus, events: Vec<EventBody>) -> (TestHub, SessionId) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let chat = hub.chat(&workspace, status, events);
    (hub, chat)
}

/// Opens the desktop app directly on `hub`, selects `chat`, and waits for its newest event to draw.
pub(crate) fn open_on_the_chat<'a>(cx: &'a mut TestAppContext, hub: &TestHub, chat: &SessionId) -> Ui<'a> {
    show_chat(Ui::open_on(cx, hub), hub, chat)
}

// Goes at client protocol 7.
pub(crate) fn open_on_the_chat_six<'a>(cx: &'a mut TestAppContext, hub: &TestHub, chat: &SessionId) -> Ui<'a> {
    let mut ui = Ui::open_on_six(cx, hub);
    ui.wait("the chat", |ui| ui.transcript().is_some());
    ui.activate_chat(chat);
    ui
}

fn show_chat<'a>(mut ui: Ui<'a>, hub: &TestHub, chat: &SessionId) -> Ui<'a> {
    let events = hub.events_from(chat, Seq::default());
    ui.wait("the chat", |ui| ui.transcript().is_some());
    ui.activate_chat(chat);
    if let Some(newest) = events.last() {
        let transcript = ui.transcript().unwrap();
        // The outline and the chat's own records come apart from its window, and each draws the rows again.
        ui.wait("the chat's newest saved window, drawn", |ui| {
            ui.cx
                .read_entity(&transcript, |t, _| t.log().through() >= newest.seq && t.window_ready() && t.all_arrived())
        });
        // The last of it can have arrived since the frame that wait drew.
        ui.frame();
    }
    ui
}

/// Creates a live scripted [`TestHub`] with one repository (`signals`), one workspace (`ledger`), and one empty idle
/// chat, and opens the desktop UI directly on it with the chat active.
pub(crate) fn scripted_workspace(cx: &mut TestAppContext) -> (TestHub, Ui<'_>) {
    let hub = TestHub::scripted();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let chat = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let ui = open_on_the_chat(cx, &hub, &chat);
    (hub, ui)
}
