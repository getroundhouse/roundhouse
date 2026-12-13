use std::path::Path;

use desktop::dictating::STATUS;
use desktop::workspace_pane::LIVE_LINE;
use dictation::EngineError;
use dictation::fake::FakeEngine;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, KeyDownEvent, KeyUpEvent, Keystroke, PlatformInput, TestAppContext};
use models::ModelFiles;
use protocol::capability::Claimed;
use protocol::event::EventBody;
use protocol::model::{RunCapabilities, RunId, SessionId, SessionStatus};
use test_hub::{Asked, TestHub, WorkerHandle};

use crate::support::{Ui, one_chat, open_on_the_chat};

pub(super) fn open_on_a_chat(cx: &mut TestAppContext) -> (TestHub, Ui<'_>) {
    let (hub, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let ui = open_on_the_chat(cx, &hub, &chat);
    (hub, ui)
}

pub(super) fn open_accepting(cx: &mut TestAppContext, status: SessionStatus) -> (TestHub, Ui<'_>, Asked) {
    let (hub, chat) = one_chat(status, Vec::new());
    let asked = hub.asked();
    let ui = open_on_the_chat(cx, &hub, &chat);
    (hub, ui, asked)
}

pub(super) fn open_with_a_repo(cx: &mut TestAppContext) -> (TestHub, Ui<'_>, Asked) {
    let hub = TestHub::new();
    hub.project("signals");
    let asked = hub.asked();
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the repository", |ui| !ui.view().records().projects().is_empty());
    (hub, ui, asked)
}

/// Attaches a live stand-in agent run to `chat` so the hub accepts `SessionDecide` and routes live worker events.
pub(super) fn attach_agent(hub: &TestHub, chat: &SessionId) -> (WorkerHandle, RunId) {
    let run = RunId::new(1);
    let mut claims = protocol::fixtures::claude_claims();
    claims.asking.questions = Some(Claimed {});
    let session = hub.update_session(chat, |s| {
        s.agent_capabilities = Some(RunCapabilities { run, claims: Box::new(claims) });
    });
    (hub.worker(&session.workspace_id), run)
}

pub(super) const SCRIPT: &[&str] = &["fix", "the", "flaky", "test", "in", "hub"];

pub(super) fn ready(ui: &mut Ui) -> FakeEngine {
    ready_with(ui, FakeEngine::new(SCRIPT))
}

pub(super) fn ready_with(ui: &mut Ui, engine: FakeEngine) -> FakeEngine {
    let ready = engine.clone();
    ui.cx.update(|cx| desktop::dictating::use_engine(ready, cx));
    // A keyboard nobody is holding, until the test says otherwise.
    on_the_keyboard(ui, false);
    ui.wait("dictation to be ready", |ui| ui.cx.update(|cx| desktop::dictating::is_ready(cx)));
    engine
}

pub(super) fn status(ui: &mut Ui) -> Option<String> {
    ui.frame();
    let said = |window: &gpui_kit::Window| window.try_find(STATUS).and_then(|l| l.label().map(str::to_string));
    ui.cx.update_window(ui.handle, |_, window, _| said(window)).unwrap()
}

pub(super) fn says(ui: &mut Ui, start: &str) {
    ui.wait(&format!("dictation to say {start:?}"), |ui| status(ui).is_some_and(|said| said.starts_with(start)));
}

pub(super) fn choose(ui: &mut Ui, choice: &str) {
    ui.pick_item("settings-dictation", choice);
}

pub(super) fn use_model(
    ui: &mut Ui,
    model_dir: &Path,
    files: ModelFiles,
    from: &str,
    load: impl Fn(&Path) -> Result<FakeEngine, EngineError> + Send + Sync + 'static,
) {
    let (model_dir, from) = (model_dir.to_path_buf(), from.to_string());
    ui.cx.update(|cx| desktop::dictating::use_model(model_dir, files, from, load, cx));
}

fn key(ui: &mut Ui, event: PlatformInput) {
    key_now(ui, event);
    ui.frame();
}

/// With nothing run after it, such as what dictation has heard.
fn key_now(ui: &mut Ui, event: PlatformInput) {
    ui.cx.update_window(ui.handle, |_, window, cx| window.dispatch_event(event, cx)).unwrap();
}

/// It dictates at once while it's held.
pub(super) fn hold_option_space(ui: &mut Ui) {
    let keystroke = Keystroke::parse("alt-space").unwrap();
    key(ui, PlatformInput::KeyDown(KeyDownEvent { keystroke, is_held: false, prefer_character_input: false }));
}

/// Whichever keys the app has been given.
pub(super) fn on_the_keyboard(ui: &mut Ui, space_down: bool) {
    ui.cx.update(|cx| dictation_ui::hold_space_down(space_down, cx));
}

pub(super) fn let_go(ui: &mut Ui) {
    key(ui, space_up());
}

fn space_up() -> PlatformInput {
    PlatformInput::KeyUp(KeyUpEvent { keystroke: Keystroke::parse("space").unwrap() })
}

pub(super) fn type_keys(ui: &mut Ui, keys: &'static str, typed: &str) {
    type_now(ui, keys, typed);
    ui.frame();
}

fn type_now(ui: &mut Ui, keys: &'static str, typed: &str) {
    let mut keystroke = Keystroke::parse(keys).unwrap();
    keystroke.key_char = Some(typed.to_string());
    ui.cx.update_window(ui.handle, |_, window, cx| window.dispatch_keystroke(keystroke, cx)).unwrap();
}

/// Lets go of Space and types with nothing run between, so the key comes before the last words have settled.
pub(super) fn let_go_and_type(ui: &mut Ui, keys: &'static str, typed: &str) {
    key_now(ui, space_up());
    type_now(ui, keys, typed);
}

pub(super) fn press_space(ui: &mut Ui) {
    type_keys(ui, "space", " ");
}

/// Whether the app took it, since the system types a space only where nothing does.
pub(super) fn repeat_space(ui: &mut Ui) -> bool {
    let mut keystroke = Keystroke::parse("space").unwrap();
    keystroke.key_char = Some(" ".to_string());
    let event = PlatformInput::KeyDown(KeyDownEvent { keystroke, is_held: true, prefer_character_input: false });
    let dispatched = ui.cx.update_window(ui.handle, |_, window, cx| window.dispatch_event(event, cx)).unwrap();
    ui.frame();
    !dispatched.propagate
}

pub(super) fn dictating(ui: &mut Ui) -> bool {
    let pane = ui.pane().unwrap();
    ui.cx.read_entity(&pane, desktop::workspace_pane::WorkspacePane::dictating)
}

pub(super) fn say(ui: &mut Ui, engine: &FakeEngine, said: &str) {
    hear(ui, &engine.saying(said));
}

/// One field dictates at a time.
pub(super) fn hear(ui: &mut Ui, audio: &[f32]) {
    ui.cx.update(|cx| dictation_ui::hear(audio, cx));
}

pub(super) fn live(ui: &mut Ui) -> Option<String> {
    ui.frame();
    let line = |window: &gpui_kit::Window| window.try_find(LIVE_LINE).and_then(|l| l.label().map(str::to_string));
    ui.cx.update_window(ui.handle, |_, window, _| line(window)).unwrap()
}

pub(super) fn hearing(ui: &mut Ui, start: &str) {
    ui.wait(&format!("the live text to start {start:?}"), |ui| live(ui).is_some_and(|text| text.starts_with(start)));
}

pub(super) fn ended(ui: &mut Ui) {
    ui.wait("the recording controls to go", |ui| !ui.has(dictation_ui::STOP));
}

pub(super) fn sent(ui: &Ui) -> bool {
    ui.events().iter().any(|e| matches!(e.body, EventBody::UserPrompt { .. }))
}

pub(super) fn open_voice_settings(ui: &mut Ui<'_>) {
    crate::settings::open_settings(ui);
    ui.click("settings-page-voice");
    ui.wait("the Voice page", |ui| ui.has("settings-dictation"));
}
