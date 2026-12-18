use std::sync::Arc;
use std::time::Duration;

use client_core::link::Waits;
use client_core::this_device::Preferences;
use client_dial::PairedHub;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, BackGestureEvent, BackGesturePhase, Bounds, ElementId, Entity,
    GestureTuning, InputEvent as _, Pixels, Point, SharedString, Task, TestAppContext, TouchEvent, TouchId, TouchPhase,
    WindowBounds, WindowOptions, point, px, size,
};
use mobile::{MemoryVault, MobileApp, Vault};
use protocol::event::{ContentBlock, EventBody, SessionEvent};
use protocol::model::{Seq, Workspace};
use protocol::pairing::PairingLink;

use super::TestDaemon;

pub(crate) const TIMEOUT: Duration = Duration::from_secs(20);
const STEP: Duration = Duration::from_millis(10);
const RETRY_WAITS: Waits = Waits::retrying(Duration::from_millis(20), Duration::from_millis(100));

pub(crate) fn id(name: &str) -> SharedString {
    SharedString::from(name.to_string())
}

pub(super) type Opened = Task<anyhow::Result<(AnyWindowHandle, Entity<MobileApp>)>>;

pub(crate) struct Phone<'a> {
    pub(crate) cx: &'a mut TestAppContext,
    pub(crate) handle: AnyWindowHandle,
    pub(crate) app: Entity<MobileApp>,
    pub(crate) vault: Arc<MemoryVault>,
    pub(crate) links: flume::Sender<String>,
    seen_approval: Seq,
}

pub(crate) fn paired_vault(daemon: &TestDaemon) -> Arc<MemoryVault> {
    let vault = Arc::new(MemoryVault::default());
    pair_in(&vault, daemon);
    vault
}

/// Pairs with the test daemon's hub as the vault's key, and keeps the hub beside any kept already, shown.
fn pair_in(vault: &MemoryVault, daemon: &TestDaemon) {
    let link = PairingLink::parse(&daemon.pairing_link()).unwrap();
    vault.keep(client_dial::pair(&link, &vault.key().unwrap(), client_endpoint::Route::Any, "phone").unwrap());
}

/// A hub the phone paired with that it never reaches, as one whose computer is asleep.
pub(crate) fn asleep() -> PairedHub {
    PairedHub {
        hub_name: "Attic".to_string(),
        hub_key: "ab".repeat(32).into(),
        relay: None,
        direct: vec!["127.0.0.1:1".parse().unwrap()],
    }
}

impl<'a> Phone<'a> {
    pub(crate) fn unpaired(cx: &'a mut TestAppContext) -> Phone<'a> {
        Phone::open(cx, Arc::new(MemoryVault::default()), Preferences::in_memory())
    }

    pub(crate) fn paired(cx: &'a mut TestAppContext, daemon: &TestDaemon) -> Phone<'a> {
        Phone::open(cx, paired_vault(daemon), Preferences::in_memory())
    }

    pub(crate) fn open(cx: &'a mut TestAppContext, vault: Arc<MemoryVault>, preferences: Preferences) -> Phone<'a> {
        Phone::opening(cx, vault, |vault, opened, options, cx| {
            mobile::open_window(vault, preferences, mobile::Settings::in_memory(), opened, options, cx)
        })
    }

    pub(super) fn opening(
        cx: &'a mut TestAppContext,
        vault: Arc<MemoryVault>,
        open: impl FnOnce(Arc<dyn Vault>, flume::Receiver<String>, WindowOptions, &mut App) -> Opened,
    ) -> Phone<'a> {
        // A hub answers on real threads, which the scheduler otherwise reports as nondeterminism.
        cx.executor().allow_parking();
        cx.update(gpui_kit::init);
        cx.update(|cx| cx.set_reduce_motion(true));
        cx.update(|cx| mobile::the_retry_waits_are(RETRY_WAITS, cx));
        let (links, opened) = flume::unbounded();
        // An iPhone's screen, in points.
        let screen = Bounds::new(point(px(0.0), px(0.0)), size(px(402.0), px(874.0)));
        let options = WindowOptions { window_bounds: Some(WindowBounds::Windowed(screen)), ..Default::default() };
        let shared: Arc<dyn Vault> = vault.clone();
        let opening = cx.update(|cx| open(shared, opened, options, cx));
        let (handle, app) = cx.foreground_executor().block_test(opening).unwrap();
        // In front, as an app the person just opened is.
        cx.update_window(handle, |_, window, _| window.activate_window()).unwrap();
        Phone { cx, handle, app, vault, links, seen_approval: Seq::default() }
    }

    pub(crate) fn is_connected(&self) -> bool {
        self.cx.read_entity(&self.app, MobileApp::is_connected)
    }

    pub(crate) fn hub_shown(&self) -> Option<protocol::model::HubKey> {
        self.cx.read_entity(&self.app, |app, _| app.hub_shown())
    }

    pub(crate) fn is_connected_to(&self, hub: &protocol::model::HubKey) -> bool {
        self.cx.read_entity(&self.app, |app, cx| app.is_connected_to(hub, cx))
    }

    pub(crate) fn has(&mut self, id: impl Into<ElementId>) -> bool {
        let id = id.into();
        self.frame();
        self.cx.update_window(self.handle, |_, window, _| window.try_find(id).is_some()).unwrap()
    }

    /// Waits until `done`, on real time, since a real hub is on the other end of the socket. The app's own timers run
    /// on the test's clock, so that moves on with it.
    #[track_caller]
    pub(crate) fn wait(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> bool) {
        let look = |phone: &mut Self| {
            phone.frame();
            let done = done(phone);
            phone.cx.executor().advance_clock(STEP);
            done
        };
        let said = |phone: &mut Self| {
            format!("the link to the hub was {}", phone.cx.read_entity(&phone.app, MobileApp::link_state))
        };
        waiting::thread::until_or_say(TIMEOUT, what, self, look, said);
    }

    pub(crate) fn frame(&mut self) {
        self.cx.run_until_parked();
        let _ = self.cx.update_window(self.handle, |_, window, cx| window.render_frame(cx));
        self.cx.run_until_parked();
    }

    pub(crate) fn tap(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        self.frame();
        self.cx.update_window(self.handle, |_, window, cx| window.click(id, cx)).unwrap();
        self.frame();
    }

    pub(crate) fn send_to_back(&mut self) {
        gpui_kit::VisualTestContext::from_window(self.handle, self.cx).deactivate_window();
        self.frame();
    }

    /// As iOS takes the app off screen, for another app or the home screen, which also sends it to the back.
    pub(crate) fn take_off_screen(&mut self) {
        let window = gpui_kit::VisualTestContext::from_window(self.handle, self.cx);
        window.simulate_visibility_change(gpui_kit::WindowVisibility::Hidden);
        self.frame();
    }

    pub(crate) fn put_on_screen(&mut self) {
        let window = gpui_kit::VisualTestContext::from_window(self.handle, self.cx);
        window.simulate_visibility_change(gpui_kit::WindowVisibility::Visible);
        self.frame();
    }

    pub(crate) fn bring_to_front(&mut self) {
        self.cx.update_window(self.handle, |_, window, _| window.activate_window()).unwrap();
        self.frame();
    }

    pub(crate) fn bounds(&mut self, id: impl Into<ElementId>) -> Bounds<Pixels> {
        let id = id.into();
        self.frame();
        self.cx.update_window(self.handle, |_, window, _| window.find(id).bounds()).unwrap()
    }

    pub(crate) fn press_long(&mut self, id: impl Into<ElementId>) {
        let at = self.bounds(id).center();
        self.touch(TouchPhase::Started, at);
        self.cx.executor().advance_clock(GestureTuning::default().long_press_duration + Duration::from_millis(1));
        self.frame();
        self.touch(TouchPhase::Ended, at);
        self.frame();
    }

    /// Swipes in from the screen's leading edge, halfway down, as iOS's back gesture does, and lets go as `ends`
    /// says. Returns whether the screen took the swipe, which is all iOS asks of the app before it lets one go on.
    pub(crate) fn swipe_back(&mut self, ends: BackGesturePhase) -> bool {
        self.frame();
        let start_position = self
            .cx
            .update_window(self.handle, |_, window, _| point(px(5.0), window.viewport_size().height / 2.0))
            .unwrap();
        let swipe = |phone: &mut Self, phase, progress| {
            let step = BackGestureEvent { phase, start_position, progress };
            phone
                .cx
                .update_window(phone.handle, |_, window, cx| window.dispatch_event(step.to_platform_input(), cx))
                .unwrap()
                .default_prevented
        };
        // UIKit gives the app the finger's touch before iOS asks whether the swipe may begin, and takes it back once it
        // does, so what the app knows of the last input is the touch, even straight after typing.
        self.touch(TouchPhase::Started, start_position);
        let taken = swipe(self, BackGesturePhase::Started, 0.0);
        if taken {
            self.touch(TouchPhase::Cancelled, start_position);
            swipe(self, BackGesturePhase::Progressed, 0.6);
            swipe(self, ends, 0.6);
        } else {
            // A swipe nothing takes is the finger's to carry across the screen, rather than a tap where it started.
            let across = start_position + point(px(200.0), px(0.0));
            self.touch(TouchPhase::Moved, across);
            self.touch(TouchPhase::Ended, across);
        }
        self.frame();
        taken
    }

    pub(crate) fn touch(&mut self, phase: TouchPhase, at: Point<Pixels>) {
        let touch = TouchEvent { id: TouchId(1), phase, position: at, predicted_position: None, force: None };
        self.cx
            .update_window(self.handle, |_, window, cx| window.dispatch_event(touch.to_platform_input(), cx))
            .unwrap();
    }

    pub(crate) fn choose(&mut self, label: &str) {
        self.frame();
        let menu = ElementId::Name("popup-menu".into());
        let (place, row) = self
            .cx
            .update_window(self.handle, |_, window, _| {
                let found = window.find_all_by_label(label).into_iter().find(|found| found.path().contains(&menu));
                let path =
                    found.unwrap_or_else(|| panic!("the open menu has nothing labelled {label}")).path().to_vec();
                // By its place in the menu too, since two rows can say the same, such as two untitled chats.
                (path[path.len() - 2].clone(), path[path.len() - 1].clone())
            })
            .unwrap();
        self.cx.update_window(self.handle, |_, window, cx| window.within(menu).within(place).click(row, cx)).unwrap();
        self.frame();
    }

    pub(crate) fn type_text(&mut self, text: &str) {
        self.cx.update_window(self.handle, |_, window, cx| window.input(text, cx)).unwrap();
        self.frame();
    }

    pub(crate) fn type_into(&mut self, field: &str, text: &str) {
        self.tap(id(field));
        self.type_text(text);
    }

    /// The list can draw client-core's records before the connection is ready, or after it went, and a tap opens
    /// nothing without one.
    pub(crate) fn open_chat(&mut self, workspace: &Workspace) {
        let row = ElementId::Name(format!("workspace-{}", workspace.id).into());
        self.wait("the workspace", |phone| phone.has(row.clone()) && phone.is_connected());
        self.tap(row);
        self.wait("its chat", |phone| phone.has("composer") && phone.transcript_shown());
    }

    pub(crate) fn send(&mut self, text: &str) {
        self.type_into("composer", text);
        self.tap("send");
    }

    /// Its status and its events come apart, so either can arrive first.
    pub(crate) fn next_open_approval(&mut self) -> Seq {
        let seen = self.seen_approval;
        let newest = |phone: &Self| {
            let transcript = phone.cx.read_entity(&phone.app, MobileApp::transcript)?;
            let approvals = phone.cx.read_entity(&transcript, |t, _| t.open_approvals());
            approvals.iter().map(|event| event.seq).filter(|seq| *seq > seen).max()
        };
        self.wait("the transcript to show the approval", |phone| newest(phone).is_some());
        self.seen_approval = newest(self).unwrap();
        self.seen_approval
    }

    pub(crate) fn chat_title(&self) -> Option<String> {
        self.cx.read_entity(&self.app, MobileApp::chat_title)
    }

    pub(crate) fn transcript_shown(&self) -> bool {
        self.cx.read_entity(&self.app, MobileApp::transcript).is_some()
    }

    pub(crate) fn chat_shown(&self) -> Option<protocol::model::SessionId> {
        self.cx.read_entity(&self.app, MobileApp::chat_shown)
    }

    pub(crate) fn shown_record(&self) -> Option<protocol::model::Session> {
        self.cx.read_entity(&self.app, MobileApp::shown_record)
    }

    pub(crate) fn chat_says(&self) -> Option<String> {
        self.cx.read_entity(&self.app, MobileApp::chat_says)
    }

    pub(crate) fn typed(&self) -> String {
        self.cx.read_entity(&self.app, MobileApp::typed).unwrap_or_default()
    }

    pub(crate) fn subagent_shown(&self) -> bool {
        self.cx.read_entity(&self.app, MobileApp::subagent_transcript).is_some()
    }

    pub(crate) fn found_starting(&mut self, part: &str) -> Option<ElementId> {
        self.frame();
        self.cx
            .update_window(self.handle, |_, window, _| {
                let mut ids = window.elements().into_iter().filter_map(|element| element.path().last().cloned());
                ids.find(|id| matches!(id, ElementId::Name(name) if name.starts_with(part)))
            })
            .unwrap()
    }

    pub(crate) fn expanded(&mut self, label: &str) -> Option<bool> {
        self.frame();
        self.cx
            .update_window(self.handle, |_, window, _| {
                window.find_all_by_label(label).first().and_then(gpui_kit::test::ElementSnapshot::expanded)
            })
            .unwrap()
    }

    pub(crate) fn has_control(&mut self, label: &str) -> bool {
        self.frame();
        self.cx.update_window(self.handle, |_, window, _| !window.find_all_by_label(label).is_empty()).unwrap()
    }

    pub(crate) fn tap_labelled(&mut self, label: &str) {
        self.frame();
        let found = self
            .cx
            .update_window(self.handle, |_, window, _| {
                window.find_all_by_label(label).first().and_then(|found| found.path().last().cloned())
            })
            .unwrap();
        self.tap(found.unwrap_or_else(|| panic!("nothing is labelled {label}")));
    }

    pub(crate) fn copied(&self) -> Option<String> {
        self.cx.read_from_clipboard().and_then(|copied| copied.text())
    }

    pub(crate) fn found_numbered(&mut self, name: &str) -> Option<ElementId> {
        self.frame();
        self.cx
            .update_window(self.handle, |_, window, _| {
                let mut ids = window.elements().into_iter().filter_map(|element| element.path().last().cloned());
                ids.find(|id| matches!(id, ElementId::NamedInteger(named, _) if named == name))
            })
            .unwrap()
    }

    pub(crate) fn tap_starting(&mut self, part: &str) {
        self.wait(&format!("something whose ID starts {part}"), |phone| phone.found_starting(part).is_some());
        let found = self.found_starting(part).unwrap();
        self.tap(found);
    }

    fn events(&self) -> Vec<SessionEvent> {
        let Some(transcript) = self.cx.read_entity(&self.app, MobileApp::transcript) else { return Vec::new() };
        self.cx.read_entity(&transcript, |t, _| (0..t.row_count()).filter_map(|row| t.event_at(row)).collect())
    }

    pub(crate) fn assistant_text(&self) -> String {
        let mut text = String::new();
        for event in self.events() {
            if let EventBody::Assistant { blocks, .. } = &event.body {
                for block in blocks {
                    if let ContentBlock::Text { text: t, .. } = block {
                        text.push_str(t);
                    }
                }
            }
        }
        text
    }

    /// A prompt sent while the agent works shows here once it's steered it rather than queued.
    pub(crate) fn prompts(&self) -> Vec<String> {
        let prompt = |event: SessionEvent| match event.body {
            EventBody::UserPrompt { prompt, .. } => Some(prompt.text),
            _ => None,
        };
        self.events().into_iter().filter_map(prompt).collect()
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn microphones(headset: Option<&str>, cx: &mut gpui_kit::App) {
    let mut inputs = vec![sound::MicrophoneChoice { id: "built-in".into(), name: "iPhone Microphone".into() }];
    if let Some(id) = headset {
        inputs.push(sound::MicrophoneChoice { id: id.into(), name: "AirPods Pro".into() });
    }
    mobile::show_microphones(sound::Microphones { default_name: None, inputs }, cx);
}
