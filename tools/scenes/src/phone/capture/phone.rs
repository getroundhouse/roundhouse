use std::sync::Arc;
use std::time::{Duration, Instant};

use client_core::ClientError;
use client_core::this_device::Preferences;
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
use mobile::{MemoryVault, MobileApp, Vault as _};
use models::ModelFile;
use parking_lot::Mutex;
use spec_screens::Picture;
use test_hub::TestHub;

use super::connection::{DirectConnect, Finds, Holding, connecting_to, kept, older, unreachable};
use crate::phone::screens::{Device, Hub, Model, SCRIPT, Screen, Step};

/// Long enough for the app to load a screen from a hub on the same machine, many times over.
const TIMEOUT: Duration = Duration::from_secs(20);
const SAME_IN_A_ROW: usize = 3;
const BETWEEN_PICTURES: Duration = Duration::from_millis(50);

pub(crate) fn take(screen: &Screen, device: Device, text_system: &Arc<dyn PlatformTextSystem>) -> Picture {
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
    finds: Arc<Mutex<Finds>>,
    _holding: Holding,
    network: mobile::Told,
    _hub: Option<TestHub>,
    _runtime: client_dial::ClientRuntime,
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

/// What the app finds when it connects, how connecting fails if it finds nothing, and the hub if there is one.
fn reaching(hub: &Hub) -> (Finds, fn(&PairedHub) -> ClientError, Option<TestHub>) {
    match hub {
        Hub::Unpaired => (Finds::TheHub, unreachable, None),
        Hub::Holds(build) => (Finds::TheHub, unreachable, Some(build())),
        Hub::NeverAnswers => {
            let hub = TestHub::new();
            hub.wire().held_list.hold();
            (Finds::TheHub, unreachable, Some(hub))
        }
        Hub::Older => (Finds::Nothing, older, None),
        Hub::Updating(percent) => (Finds::AnUpdate(*percent), unreachable, None),
        Hub::Unreachable => (Finds::Nothing, unreachable, None),
    }
}

fn startup(runtime: &client_dial::ClientRuntime, vault: Arc<MemoryVault>) -> mobile::Startup {
    // No app opens a link here.
    let (_, links) = flume::unbounded();
    mobile::Startup {
        runtime: runtime.handle().clone(),
        hubs: vault.load(),
        vault,
        preferences: Preferences::in_memory(),
        links,
    }
}

impl Phone {
    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    fn open(hub: &Hub, device: Device, text_system: &Arc<dyn PlatformTextSystem>) -> Phone {
        let dir = tempfile::Builder::new().prefix("phone-gallery-").tempdir().unwrap();
        let vault = Arc::new(MemoryVault::default());
        if !matches!(hub, Hub::Unpaired) {
            vault.save(&kept()).unwrap();
        }
        let (finds, fails, live_hub) = reaching(hub);
        let mut cx = HeadlessAppContext::with_platform(
            text_system.clone(),
            Arc::new(mobile::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        // The hub answers on real threads, which the scheduler otherwise reports as nondeterminism.
        cx.allow_parking();
        cx.update(headless::init);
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
        let connector = live_hub.as_ref().map(|hub| Arc::new(hub.connector_with_seven()) as DirectConnect);
        let finds = Arc::new(Mutex::new(finds));
        let (holding, connect) = connecting_to(connector, finds.clone(), fails);
        let options = window_on(device);
        let runtime = client_dial::ClientRuntime::new("gallery-phone").unwrap();
        let startup = startup(&runtime, vault);
        let opening = cx.update(|cx| mobile::open_window_connecting(startup, connect, options, cx));
        let (handle, app) = cx.foreground_executor().block_test(opening).unwrap();
        // Scrollbars hold visible for 2 s by the wall clock after a scroll; zeroing the idle hold keeps still captures
        // free of transient scrollbars regardless of machine speed.
        cx.update(|cx| {
            let scrollbar = &mut cx.global_mut::<gpui_kit::base::Theme>().scrollbar;
            let motion = scrollbar.motion().with_idle(Duration::ZERO);
            *scrollbar = scrollbar.clone().with_motion(motion);
        });
        let network = mobile::Told::on_wifi();
        let mut phone =
            Phone { cx, handle, app, finds, _holding: holding, network, _hub: live_hub, _runtime: runtime, dir };
        phone.wait_for_hub(hub);
        phone
    }

    fn wait_for_hub(&mut self, hub: &Hub) {
        match hub {
            Hub::Holds(_) => {
                self.until("the app to connect", |phone| phone.cx.update(|cx| phone.app.read(cx).is_connected(cx)));
                self.wait_for(&id_of("workspace-search"));
            }
            // The workspace subscription answers while the connection is still catching up.
            Hub::NeverAnswers => self.wait_for(&id_of("workspace-search")),
            Hub::Updating(_) => self.wait_for_update(),
            Hub::Unpaired | Hub::Older | Hub::Unreachable => {}
        }
    }

    fn wait_for_update(&mut self) {
        self.until("the app to show the update", |phone| {
            phone.cx.advance_clock(Duration::from_secs(1));
            phone.cx.update(|cx| phone.app.read(cx).shows_hub_updating(cx))
        });
    }

    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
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
                    phone.cx.update(|cx| {
                        let chat = phone.app.read(cx).transcript(cx);
                        chat.as_ref().is_some_and(|t| t.read(cx).log().outline_ready()) && loaded(chat, cx)
                    })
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
            Step::BrowseOutline { latest } => self.browse_outline(*latest),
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
            Step::Recordings(bytes) => self.cx.update(|cx| client_ui::recordings::recordings_take(*bytes, cx)),
            Step::Microphones(headset) => self.cx.update(|cx| crate::microphones(*headset, cx)),
            Step::OnMobileData => self.network.set_on_mobile_data(true),
            Step::UntilReady => self.until("dictation to be ready", |phone| {
                phone.cx.update(|cx| matches!(mobile::readiness(cx), dictation::Readiness::Ready))
            }),
            Step::Dictate { said, shows } => self.dictate(said, shows),
            Step::LoseTheHub => self.lose_the_hub(Finds::Nothing),
            Step::UpdateTheHub(percent) => self.update_the_hub(*percent),
        }
        if matches!(step, Step::OpenChat(_) | Step::Tap("back")) {
            // A tap leaves no pointer hovering over a control in the chat or the list it came from.
            self.cx
                .update_window(self.handle, |_, window, cx| window.simulate_mouse_move(point(px(0.0), px(0.0)), cx))
                .unwrap();
        }
    }

    fn lose_the_hub(&mut self, then: Finds) {
        *self.finds.lock() = then;
        let app = self.app.clone();
        self.cx.update(|cx| app.update(cx, MobileApp::connect_again));
        self.until("the app to find the hub gone", |phone| phone.cx.update(|cx| !phone.app.read(cx).is_connected(cx)));
    }

    fn update_the_hub(&mut self, percent: u8) {
        self.lose_the_hub(Finds::AnUpdate(percent));
        self.wait_for_update();
    }

    /// What isn't here can't be downloaded, since there's nowhere to download it from, but for a stalled download.
    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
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
        self.cx.update(|cx| mobile::use_model(self.dir.path(), setup, network, cx));
    }

    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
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

    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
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

    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    fn choose(&mut self, label: &'static str) {
        self.until(&format!("{label} in the menu"), |phone| {
            phone
                .cx
                .update_window(phone.handle, |_, window, cx| {
                    let menu = id_of(MENU);
                    let found = window.find_all_by_label(label).into_iter().find(|found| found.path().contains(&menu));
                    let Some(found) = found else { return false };
                    let [.., place, row] = found.path() else { panic!("missing menu row for {label}") };
                    window.within(menu).within(place.clone()).click(row.clone(), cx);
                    true
                })
                .unwrap()
        });
    }

    /// Something drawn from what's still loading can't be tapped until it's there.
    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    pub(super) fn tap(&mut self, id: &'static str) {
        let id = id_of(id);
        self.wait_for(&id);
        self.cx.update_window(self.handle, |_, window, cx| window.click(id, cx)).unwrap();
    }

    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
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

    pub(super) fn settle(&mut self) -> Picture {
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

    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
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

    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    pub(super) fn frame(&mut self) {
        self.cx.run_until_parked();
        self.cx.update_window(self.handle, |_, window, cx| window.render_frame(cx)).unwrap();
        self.cx.run_until_parked();
    }

    /// Closes the window before the hub goes, so the app doesn't see it go and try to connect again.
    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    fn close(mut self) {
        self.cx.update_window(self.handle, |_, window, _| window.remove_window()).unwrap();
        self.cx.run_until_parked();
    }
}

pub(super) const MENU: &str = "popup-menu";

pub(super) fn id_of(id: &'static str) -> ElementId {
    SharedString::from(id).into()
}

fn loaded(transcript: Option<gpui_kit::Entity<client_transcript::Transcript>>, cx: &gpui_kit::App) -> bool {
    transcript.is_some_and(|transcript| {
        let transcript = transcript.read(cx);
        transcript.window_ready() && transcript.row_count() > 0
    })
}
