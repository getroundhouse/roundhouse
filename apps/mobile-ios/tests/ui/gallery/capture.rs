//! Opens the real app on a screen's hub, in a window the size of a phone's or an iPad's screen that's never on screen,
//! does what the screen says, and takes its picture.

#![cfg(test)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use client_core::{ClientError, Connection, RemoteHub, fake_hub, stand_in_hub};
use dictation::empty_model;
use dictation::fake::FakeEngine;
use fetching::serving::{Reply, serve};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    AnyWindowHandle, Bounds, Edges, ElementId, Entity, GestureTuning, HeadlessAppContext, InputEvent as _, Pixels,
    PlatformTextSystem, Point, SharedString, TouchEvent, TouchId, TouchPhase, WindowBounds, WindowOptions, point, px,
    size,
};
use image::RgbaImage;
use mobile::{MemoryVault, MobileApp, Vault as _};
use models::ModelFile;
use protocol::client::{ApiError, CLIENT_PROTOCOL_VERSION, HubRefusing};
use protocol::pairing::Fingerprint;
use protocol::versions::Versions;
use spec_screens::Picture;

use super::screens::{Device, Hub, Model, SCRIPT, Screen, Step};

/// Long enough for the app to load a screen from a hub on the same machine, many times over.
const TIMEOUT: Duration = Duration::from_secs(20);
/// How many pictures in a row have to match before a screen counts as finished drawing.
const SAME_IN_A_ROW: usize = 3;
const BETWEEN_PICTURES: Duration = Duration::from_millis(50);

/// What the made-up hub is called, and where a phone would look for it.
pub(super) const HUB_NAME: &str = "Ada’s Mac mini";
pub(super) const HUB_HOSTS: [&str; 2] = ["adas-mac-mini.local:7421", "192.168.1.20:7421"];

/// The screen's picture, on `device`, of the whole window.
pub(super) fn take(screen: &Screen, device: Device, text_system: &Arc<dyn PlatformTextSystem>) -> Picture {
    let mut phone = Phone::open(&screen.hub, device, text_system);
    // The app holds dictation, asking first, as it does once it starts, unless the screen gives it a model of its own.
    let own_model = screen.steps.iter().any(|step| matches!(step, Step::Model(_)));
    if matches!(screen.hub, Hub::Holds(_)) && !own_model {
        phone.give_dictation(&Model::NoneOfIt);
    }
    for step in screen.steps {
        phone.step(step);
    }
    let picture = phone.settle();
    phone.close();
    picture
}

struct Phone {
    cx: HeadlessAppContext,
    handle: AnyWindowHandle,
    app: Entity<MobileApp>,
    /// Pairing links, as the Camera app opens them.
    links: flume::Sender<String>,
    /// Whether the hub can still be reached, for a screen that loses it.
    reachable: Arc<AtomicBool>,
    /// The network the phone is on, which is Wi-Fi until a screen says it's mobile data.
    network: mobile::Told,
    _serving: Option<fake_hub::Serving>,
    /// The screen's own directory, for its hub's socket, which goes with it.
    dir: tempfile::TempDir,
}

/// A window the size of `device`'s screen, which is never on screen.
fn window_on(device: Device) -> WindowOptions {
    let (width, height) = device.size();
    let screen = Bounds::new(point(px(0.), px(0.)), size(px(width), px(height)));
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(screen)),
        focus: false,
        show: false,
        ..Default::default()
    }
}

impl Phone {
    fn open(hub: &Hub, device: Device, text_system: &Arc<dyn PlatformTextSystem>) -> Phone {
        // Under /tmp because of the socket path limit.
        let dir = tempfile::Builder::new().prefix("phone-gallery-").tempdir_in("/tmp").unwrap();
        let socket = dir.path().join("hub.sock");
        let vault = Arc::new(MemoryVault::default());
        let reachable = Arc::new(AtomicBool::new(true));
        let mut fails: fn(&RemoteHub) -> ClientError = unreachable;
        let serving = match hub {
            Hub::Unpaired => None,
            Hub::Holds(world) => {
                vault.save(&paired()).unwrap();
                Some(fake_hub::serve(&socket, world()))
            }
            Hub::NeverAnswers => {
                stand_in_hub::listen(&socket, |_| stand_in_hub::Does::Nothing);
                vault.save(&paired()).unwrap();
                None
            }
            Hub::Older => {
                reachable.store(false, Ordering::Relaxed);
                fails = older;
                vault.save(&paired()).unwrap();
                None
            }
            Hub::Unreachable => {
                reachable.store(false, Ordering::Relaxed);
                vault.save(&paired()).unwrap();
                None
            }
        };
        let mut cx = HeadlessAppContext::with_platform(
            text_system.clone(),
            Arc::new(mobile::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        // The hub answers on real threads, which the scheduler otherwise reports as nondeterminism.
        cx.allow_parking();
        cx.update(gpui_kit::init);
        // Nothing moves, so a mark holds still, and the time holds still too, so how long ago something was is the
        // same on every run.
        cx.update(|cx| {
            look::hold_still(fake_hub::NOW_MS, cx);
            let safe_area =
                Edges { top: px(device.status_bar()), bottom: px(device.home_indicator()), ..Edges::default() };
            mobile::the_safe_area_is(safe_area, cx);
        });
        // The app loads the highlighter on a thread of its own, and draws code plain until it has.
        look::preload_highlighting();
        let (links, opened) = flume::unbounded();
        let connect = connecting_to(socket, reachable.clone(), fails);
        let options = window_on(device);
        let (handle, app) =
            cx.update(|cx| mobile::open_window_connecting(vault, opened, connect, options, cx)).unwrap();
        let network = mobile::Told::on_wifi();
        let mut phone = Phone { cx, handle, app, links, reachable, network, _serving: serving, dir };
        if let Hub::Holds(_) = hub {
            phone.until("the app to connect", |phone| phone.cx.update(|cx| phone.app.read(cx).is_connected(cx)));
        }
        phone
    }

    fn step(&mut self, step: &Step) {
        match step {
            Step::Tap(id) => self.tap(id),
            Step::OpenChat(row) => {
                self.tap(row);
                self.until("the chat to load", |phone| {
                    phone.cx.update(|cx| loaded(phone.app.read(cx).transcript(cx), cx))
                });
            }
            Step::OpenSubagent(open) => {
                self.tap(open);
                self.until("the subagent's work to load", |phone| {
                    phone.cx.update(|cx| loaded(phone.app.read(cx).subagent_transcript(cx), cx))
                });
            }
            Step::Type(text) => {
                self.frame();
                self.cx.update_window(self.handle, |_, window, cx| window.input(text, cx)).unwrap();
            }
            Step::OpenLink(link) => {
                self.links.send(link()).unwrap();
            }
            Step::WaitFor(id) => self.wait_for(&id_of(id)),
            Step::PressLong(id) => self.press_long(id_of(id)),
            Step::PressLongNumbered(name) => {
                let first = move |window: &gpui_kit::Window| {
                    let ids = window.elements().into_iter().filter_map(|e| e.path().last().cloned());
                    ids.into_iter().find(|id| matches!(id, ElementId::NamedInteger(named, _) if named == name))
                };
                self.until(&format!("something whose ID is {name} and a number"), |phone| {
                    phone.cx.update_window(phone.handle, |_, window, _| first(window).is_some()).unwrap()
                });
                let found = self.cx.update_window(self.handle, |_, window, _| first(window).unwrap()).unwrap();
                self.press_long(found);
            }
            Step::TapStarting(part) => self.tap_starting(part),
            Step::Choose(label) => self.choose(label),
            Step::Model(model) => self.give_dictation(model),
            Step::OnMobileData => self.network.set_on_mobile_data(true),
            Step::UntilReady => self.until("dictation to be ready", |phone| {
                phone.cx.update(|cx| matches!(mobile::readiness(cx), dictation::Readiness::Ready))
            }),
            Step::Dictate { said, shows } => self.dictate(said, shows),
            Step::LoseTheHub => {
                self.reachable.store(false, Ordering::Relaxed);
                let app = self.app.clone();
                self.cx.update(|cx| app.update(cx, MobileApp::connect_again));
                self.until("the app to find the hub gone", |phone| {
                    phone.cx.update(|cx| !phone.app.read(cx).is_connected(cx))
                });
            }
        }
    }

    /// Gives dictation a made-up model as big as the real one, with as much of it on the phone as `model` says, or one
    /// the phone can't run, which hears [`SCRIPT`]. What isn't here can't be downloaded, since there's nowhere to
    /// download it from, but for a stalled download, whose server sends none of it.
    fn give_dictation(&mut self, model: &Model) {
        let models = self.dir.path().join("models");
        let (here, runs_here): (&[ModelFile], fn() -> bool) = match model {
            Model::Here => (empty_model::MODEL.files, || true),
            Model::Half | Model::HalfStalled => (&[empty_model::HALF], || true),
            Model::NoneOfIt => (&[], || true),
            Model::CantRun => (&[], || false),
        };
        empty_model::put(&models, here).unwrap();
        let from = match model {
            Model::HalfStalled => {
                // Says the file is all there, and sends none of it until the gallery ends.
                let rest = usize::try_from(empty_model::OTHER_HALF.size_bytes).unwrap();
                let (stalled, _never) = Reply::cut_off(Vec::new(), rest).held_after(0);
                serve(vec![(empty_model::OTHER_HALF.path.to_string(), vec![stalled])]).unwrap().base
            }
            Model::Here | Model::Half | Model::NoneOfIt | Model::CantRun => String::new(),
        };
        let load: dictation::Load = Arc::new(|_| Ok(Box::new(FakeEngine::new(SCRIPT)) as Box<dyn dictation::Engine>));
        let setup = dictation::Setup { files: empty_model::MODEL, dir: models, from, load, runs_here };
        let network = Arc::new(self.network.clone());
        self.cx.update(|cx| mobile::use_model(setup, network, cx));
    }

    /// Says `said` to what's being dictated, and waits for the line under what's typed to show `shows`.
    fn dictate(&mut self, said: &str, shows: &str) {
        let audio = FakeEngine::new(SCRIPT).saying(said);
        self.cx.update(|cx| dictation_ui::hear(&audio, cx));
        let live = |window: &gpui_kit::Window| {
            window.try_find(dictation_ui::LIVE_LINE).and_then(|line| line.label().map(str::to_string))
        };
        self.until(&format!("the live text to be {shows:?}"), |phone| {
            phone.cx.update_window(phone.handle, |_, window, _| live(window)).unwrap().as_deref() == Some(shows)
        });
    }

    /// Holds a finger on `id` until its menu opens, then lets go.
    fn press_long(&mut self, id: ElementId) {
        self.wait_for(&id);
        let at = self.cx.update_window(self.handle, |_, window, _| window.find(id).bounds().center()).unwrap();
        self.touch(TouchPhase::Started, at);
        // The app's clock is the test's, which moves only when it's told to.
        self.cx.advance_clock(GestureTuning::default().long_press_duration + Duration::from_millis(1));
        self.wait_for(&id_of(MENU));
        self.touch(TouchPhase::Ended, at);
    }

    /// Taps the first element drawn whose ID starts with `part`, once there is one.
    fn tap_starting(&mut self, part: &'static str) {
        let first = |window: &gpui_kit::Window| {
            let ids = window.elements().into_iter().filter_map(|e| e.path().last().cloned());
            ids.into_iter().find(|id| matches!(id, ElementId::Name(name) if name.starts_with(part)))
        };
        self.until(&format!("something whose ID starts {part}"), |phone| {
            phone.cx.update_window(phone.handle, |_, window, _| first(window).is_some()).unwrap()
        });
        let found = self.cx.update_window(self.handle, |_, window, _| first(window).unwrap()).unwrap();
        self.cx.update_window(self.handle, |_, window, cx| window.click(found, cx)).unwrap();
    }

    /// Taps the row labelled `label` in the menu that's open.
    fn choose(&mut self, label: &'static str) {
        let menu = id_of(MENU);
        self.wait_for(&menu);
        let (place, row) = self
            .cx
            .update_window(self.handle, |_, window, _| {
                let mut found = window.find_all_by_label(label).into_iter();
                let path =
                    found.find(|found| found.path().contains(&menu)).expect("the row is in the menu").path().to_vec();
                // By its place in the menu too, since two rows can say the same, such as two untitled chats.
                (path[path.len() - 2].clone(), path[path.len() - 1].clone())
            })
            .unwrap();
        let scope = menu.clone();
        self.cx.update_window(self.handle, |_, window, cx| window.within(scope).within(place).click(row, cx)).unwrap();
    }

    fn touch(&mut self, phase: TouchPhase, at: Point<Pixels>) {
        let touch = TouchEvent { id: TouchId(1), phase, position: at, predicted_position: None, force: None };
        self.cx
            .update_window(self.handle, |_, window, cx| window.dispatch_event(touch.to_platform_input(), cx))
            .unwrap();
    }

    /// Something drawn from what's still loading can't be tapped until it's there.
    fn tap(&mut self, id: &'static str) {
        let id = id_of(id);
        self.wait_for(&id);
        self.cx.update_window(self.handle, |_, window, cx| window.click(id, cx)).unwrap();
    }

    fn wait_for(&mut self, id: &ElementId) {
        self.until(&format!("{id:?} to be drawn"), |phone| {
            let found = id.clone();
            phone.cx.update_window(phone.handle, |_, window, _| window.try_find(found).is_some()).unwrap()
        });
    }

    /// Draws until `done`, and fails once the time's up.
    fn until(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> bool) {
        waiting::thread::until(TIMEOUT, format!("timed out waiting for {what}"), || {
            self.frame();
            done(self)
        });
    }

    /// Draws until [`SAME_IN_A_ROW`] pictures match, or the time's up.
    fn settle(&mut self) -> Picture {
        let deadline = Instant::now() + TIMEOUT;
        let (mut last, mut same) = (self.picture(), 1);
        while same < SAME_IN_A_ROW && Instant::now() < deadline {
            // What mustn't happen is the screen changing between pictures.
            waiting::thread::for_what_mustnt_happen(BETWEEN_PICTURES);
            let next = self.picture();
            same = if next == last { same + 1 } else { 1 };
            last = next;
        }
        Picture { image: last, settled: same >= SAME_IN_A_ROW }
    }

    fn picture(&mut self) -> RgbaImage {
        self.frame();
        self.cx.capture_screenshot(self.handle).unwrap()
    }

    fn frame(&mut self) {
        self.cx.run_until_parked();
        self.cx.update_window(self.handle, |_, window, cx| window.render_frame(cx)).unwrap();
        self.cx.run_until_parked();
    }

    /// Before the hub goes, so the app doesn't see it go and try to connect again.
    fn close(mut self) {
        self.cx.update_window(self.handle, |_, window, _| window.remove_window()).unwrap();
        self.cx.run_until_parked();
    }
}

/// The ID the kit gives the menu that's open.
const MENU: &str = "popup-menu";

fn id_of(id: &'static str) -> ElementId {
    SharedString::from(id).into()
}

/// Whether there's a transcript with every row it holds.
fn loaded(transcript: Option<gpui_kit::Entity<transcript::Transcript>>, cx: &gpui_kit::App) -> bool {
    transcript.is_some_and(|transcript| {
        let transcript = transcript.read(cx);
        transcript.loaded_events() == transcript.row_count() && transcript.row_count() > 0
    })
}

/// What the phone keeps of the hub it paired with.
fn paired() -> RemoteHub {
    RemoteHub {
        hub_name: HUB_NAME.to_string(),
        hosts: HUB_HOSTS.map(str::to_string).to_vec(),
        fingerprint: Fingerprint::of_sha256([1; 32]),
        device_id: "dev-1".into(),
        token: "made-up".into(),
    }
}

/// Connects to the screen's hub on its socket, while it's `reachable`, and fails as `fails` says otherwise, such as a
/// phone off the hub's network does.
fn connecting_to(
    socket: PathBuf,
    reachable: Arc<AtomicBool>,
    fails: fn(&RemoteHub) -> ClientError,
) -> impl Fn(&RemoteHub) -> Result<Connection, ClientError> + Send + Sync + 'static {
    move |hub| {
        if reachable.load(Ordering::Relaxed) { connect(&socket) } else { Err(fails(hub)) }
    }
}

fn connect(socket: &Path) -> Result<Connection, ClientError> {
    Connection::connect(socket, "roundhouse-ios")
}

fn unreachable(hub: &RemoteHub) -> ClientError {
    let timed_out = std::io::Error::new(std::io::ErrorKind::TimedOut, "timed out");
    ClientError::Unreachable { hosts: hub.hosts.clone(), last: Some(timed_out), not_pinned: Vec::new() }
}

/// The refusal of a hub that's a protocol break behind the app.
fn older(_: &RemoteHub) -> ClientError {
    let speaks = Versions::only(CLIENT_PROTOCOL_VERSION - 1);
    ApiError::versions_differ("refused", HubRefusing { version: "0.9.0".to_string(), speaks }).into()
}
