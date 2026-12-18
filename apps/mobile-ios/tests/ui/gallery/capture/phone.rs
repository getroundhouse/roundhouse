#![cfg(test)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use client_core::this_device::Preferences;
use client_core::{ClientError, Connection, Introduction};
use client_dial::PairedHub;
use dictation::fake::FakeEngine;
use dictation::{DoesntRunHere, empty_model};
use fetching::serving::{Reply, serve};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    AnyWindowHandle, Bounds, Edges, ElementId, Entity, HeadlessAppContext, PlatformTextSystem, SharedString,
    WindowBounds, WindowOptions, point, px, size,
};
use image::RgbaImage;
use mobile::{MemoryVault, MobileApp, PairedHubs, Vault as _};
use models::ModelFile;
use protocol::client::{ApiError, CLIENT_PROTOCOL_VERSION, HubRefusing};
use protocol::versions::Versions;
use spec_screens::Picture;
use test_hub::TestHub;

use crate::gallery::screens::{Device, Hub, Model, SCRIPT, Screen, Step};

/// Long enough for the app to load a screen from a hub on the same machine, many times over.
const TIMEOUT: Duration = Duration::from_secs(20);
const SAME_IN_A_ROW: usize = 3;
const BETWEEN_PICTURES: Duration = Duration::from_millis(50);

const HUB_NAME: &str = "Ada’s Mac mini";
const HUB_RELAY: &str = "https://usw1.relay.getroundhouse.dev/";

pub(in crate::gallery) fn take(screen: &Screen, device: Device, text_system: &Arc<dyn PlatformTextSystem>) -> Picture {
    let mut phone = Phone::open(&screen.hub, device, text_system);
    // The app holds dictation, asking first, as it does once it starts, unless the screen gives it a model.
    let own_model = screen.steps.iter().any(Step::gives_model);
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

pub(super) struct Phone {
    pub(super) cx: HeadlessAppContext,
    pub(super) handle: AnyWindowHandle,
    app: Entity<MobileApp>,
    reachable: Arc<AtomicBool>,
    network: mobile::Told,
    _hub: Option<TestHub>,
    dir: tempfile::TempDir,
}

fn window_on(device: Device) -> WindowOptions {
    let (width, height) = device.size();
    let screen = Bounds::new(point(px(0.0), px(0.0)), size(px(width), px(height)));
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(screen)),
        focus: false,
        show: false,
        ..Default::default()
    }
}

impl Phone {
    fn open(hub: &Hub, device: Device, text_system: &Arc<dyn PlatformTextSystem>) -> Phone {
        let dir = tempfile::Builder::new().prefix("phone-gallery-").tempdir().unwrap();
        let vault = Arc::new(MemoryVault::default());
        let reachable = Arc::new(AtomicBool::new(true));
        let mut fails: fn(&PairedHub) -> ClientError = unreachable;
        let mut live_hub = None;
        match hub {
            Hub::Unpaired => {}
            Hub::Holds(build) => {
                vault.save(&kept()).unwrap();
                live_hub = Some(build());
            }
            Hub::NeverAnswers => {
                vault.save(&kept()).unwrap();
                let hub = TestHub::new();
                hub.wire().held_list.hold();
                live_hub = Some(hub);
            }
            Hub::Older => {
                reachable.store(false, Ordering::Relaxed);
                fails = older;
                vault.save(&kept()).unwrap();
            }
            Hub::Unreachable => {
                reachable.store(false, Ordering::Relaxed);
                vault.save(&kept()).unwrap();
            }
        }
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
            look::hold_still(test_hub::NOW_MS, cx);
            let safe_area =
                Edges { top: px(device.status_bar()), bottom: px(device.home_indicator()), ..Edges::default() };
            mobile::the_safe_area_is(safe_area, cx);
        });
        // The app loads the highlighter on a separate thread, and draws code plain until it has.
        look::preload_highlighting();
        // No app opens a link here.
        let (_, opened) = flume::unbounded();
        let connector = live_hub.as_ref().map(|hub| Arc::new(hub.connector()) as DirectConnect);
        let connect = connecting_to(connector, reachable.clone(), fails);
        let options = window_on(device);
        let opening = cx
            .update(|cx| mobile::open_window_connecting(vault, Preferences::in_memory(), opened, connect, options, cx));
        let (handle, app) = cx.foreground_executor().block_test(opening).unwrap();
        // Scrollbars hold visible for 2 s by the wall clock after a scroll; zeroing the idle hold keeps still captures
        // free of transient scrollbars regardless of machine speed.
        cx.update(|cx| {
            let scrollbar = &mut cx.global_mut::<gpui_kit::base::Theme>().scrollbar;
            let motion = scrollbar.motion().with_idle(Duration::ZERO);
            *scrollbar = scrollbar.clone().with_motion(motion);
        });
        let network = mobile::Told::on_wifi();
        let mut phone = Phone { cx, handle, app, reachable, network, _hub: live_hub, dir };
        phone.wait_for_hub(hub);
        phone
    }

    fn wait_for_hub(&mut self, hub: &Hub) {
        match hub {
            Hub::Holds(_) => {
                self.until("the app to connect", |phone| phone.cx.update(|cx| phone.app.read(cx).is_connected(cx)));
            }
            // The list stays held, so this connection never catches up.
            Hub::NeverAnswers => {
                self.until("the first snapshot", |phone| phone.cx.update(|cx| phone.app.read(cx).has_snapshot(cx)));
            }
            Hub::Unpaired | Hub::Older | Hub::Unreachable => {}
        }
    }

    pub(super) fn step(&mut self, step: &Step) {
        match step {
            Step::Sequence(steps) => {
                for step in *steps {
                    self.step(step);
                }
            }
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
            Step::WaitFor(id) => self.wait_for(&id_of(id)),
            Step::PasteScreenshot { caption } => self.paste_screenshot(caption),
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
            Step::Microphones(headset) => self.cx.update(|cx| crate::support::microphones(*headset, cx)),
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
        if matches!(step, Step::OpenChat(_) | Step::Tap("back")) {
            // A tap leaves no pointer hovering over a control in the chat or the list it came from.
            self.cx
                .update_window(self.handle, |_, window, cx| window.simulate_mouse_move(point(px(0.0), px(0.0)), cx))
                .unwrap();
        }
    }

    /// What isn't here can't be downloaded, since there's nowhere to download it from, but for a stalled download.
    fn give_dictation(&mut self, model: &Model) {
        let models = self.dir.path().join("models");
        let (here, runs_here): (&[ModelFile], _) = match model {
            Model::Here => (empty_model::MODEL.files, Ok(())),
            Model::Half | Model::HalfStalled => (&[empty_model::HALF], Ok(())),
            Model::NoneOfIt => (&[], Ok(())),
            Model::CantRun => (&[], Err(DoesntRunHere::TooLittleMemory)),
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
        let runs_here = dictation::RunsHere::Known(runs_here);
        let setup = dictation::Setup { files: empty_model::MODEL, dir: models, from, load, runs_here };
        let network = Arc::new(self.network.clone());
        self.cx.update(|cx| mobile::use_model(setup, network, cx));
    }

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

    /// Something drawn from what's still loading can't be tapped until it's there.
    pub(super) fn tap(&mut self, id: &'static str) {
        let id = id_of(id);
        self.wait_for(&id);
        self.cx.update_window(self.handle, |_, window, cx| window.click(id, cx)).unwrap();
    }

    pub(super) fn wait_for(&mut self, id: &ElementId) {
        self.until(&format!("{id:?} to be drawn"), |phone| {
            let found = id.clone();
            phone.cx.update_window(phone.handle, |_, window, _| window.try_find(found).is_some()).unwrap()
        });
    }

    fn until(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> bool) {
        waiting::thread::until(TIMEOUT, format!("timed out waiting for {what}"), || {
            self.frame();
            done(self)
        });
    }

    fn settle(&mut self) -> Picture {
        let deadline = Instant::now() + TIMEOUT;
        let (mut last, mut same) = (self.picture(), 1);
        while same < SAME_IN_A_ROW && Instant::now() < deadline {
            waiting::thread::for_what_mustnt_happen(BETWEEN_PICTURES);
            let next = self.picture();
            same = if next == last { same + 1 } else { 1 };
            last = next;
        }
        Picture { image: last, settled: same >= SAME_IN_A_ROW }
    }

    fn picture(&mut self) -> RgbaImage {
        waiting::thread::until_ok(TIMEOUT, || {
            self.frame();
            let unsaid = self.cx.update(|cx| self.app.read(cx).unsaid_references(cx));
            if unsaid.is_empty() {
                Ok(())
            } else {
                Err(format!("timed out waiting for the hub to say what {} is", unsaid.join(", ")))
            }
        });
        self.cx.capture_screenshot(self.handle).unwrap()
    }

    pub(super) fn frame(&mut self) {
        self.cx.run_until_parked();
        self.cx.update_window(self.handle, |_, window, cx| window.render_frame(cx)).unwrap();
        self.cx.run_until_parked();
    }

    /// Closes the window before the hub goes, so the app doesn't see it go and try to connect again.
    fn close(mut self) {
        self.cx.update_window(self.handle, |_, window, _| window.remove_window()).unwrap();
        self.cx.run_until_parked();
    }
}

pub(super) const MENU: &str = "popup-menu";

pub(super) fn id_of(id: &'static str) -> ElementId {
    SharedString::from(id).into()
}

fn loaded(transcript: Option<gpui_kit::Entity<transcript::Transcript>>, cx: &gpui_kit::App) -> bool {
    transcript.is_some_and(|transcript| {
        let transcript = transcript.read(cx);
        transcript.loaded_events() == transcript.row_count() && transcript.row_count() > 0
    })
}

/// The hub the screens are of, shown, with another paired after it, which only the hub switcher shows.
fn kept() -> PairedHubs {
    let shown = PairedHub {
        hub_name: HUB_NAME.to_string(),
        hub_key: "ab".repeat(32).into(),
        relay: Some(HUB_RELAY.to_string()),
        direct: Vec::new(),
    };
    let another = PairedHub { hub_name: "Studio".to_string(), hub_key: "cd".repeat(32).into(), ..shown.clone() };
    let mut hubs = PairedHubs::default();
    hubs.keep(shown.clone());
    hubs.keep(another);
    hubs.show(&shown.hub_key);
    hubs
}

type DirectConnect = Arc<dyn Fn(&Introduction) -> Result<Connection, ClientError> + Send + Sync>;

fn connecting_to(
    connector: Option<DirectConnect>,
    reachable: Arc<AtomicBool>,
    fails: fn(&PairedHub) -> ClientError,
) -> impl Fn(&PairedHub) -> Result<Connection, ClientError> + Send + Sync + 'static {
    move |hub| {
        if !reachable.load(Ordering::Relaxed) {
            return Err(fails(hub));
        }
        if let Some(connect) = &connector {
            return connect(&Introduction::from("roundhouse-ios"));
        }
        Err(fails(hub))
    }
}

fn unreachable(_: &PairedHub) -> ClientError {
    let timed_out = std::io::Error::new(std::io::ErrorKind::TimedOut, "timed out");
    ClientError::Io(timed_out)
}

fn older(_: &PairedHub) -> ClientError {
    let speaks = Versions::only(CLIENT_PROTOCOL_VERSION - 1);
    ApiError::versions_differ("refused", HubRefusing { version: "0.9.0".to_string(), speaks }).into()
}
