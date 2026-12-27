use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use desktop::app::{HubSource, Linking};
use gpui_kit::{HeadlessAppContext, Pixels, PlatformTextSystem, px, size};
use test_hub::TestHub;

use super::Driver;
use crate::gallery::frame;
use crate::gallery::steps::Step;
use crate::support::hub_source;

/// The key the app dials the gallery's hub as, so a world puts a chat's conversation on it to have it here.
pub(crate) const THIS_MAC: &str = "this-mac";

#[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
fn connect(
    runtime: &tokio::runtime::Handle,
    dir: &Path,
    build_hub: Option<fn() -> TestHub>,
    steps: &[Step],
    client_six: bool,
) -> (HubSource, Option<TestHub>) {
    let hub = hub_source(runtime, dir, test_hub::BUILD, test_hub::BUILD_NUMBER);
    let Some(build) = build_hub else { return (hub, None) };
    std::fs::create_dir_all(&hub.paths.data_dir).unwrap();
    this_mac(&hub.paths.data_dir);
    let started = build();
    started.keep_terminal_sizes();
    if steps.iter().any(|s| matches!(s, Step::KeepInMenuBar)) {
        std::fs::write(hub.paths.data_dir.join("settings.json"), r#"{"keep_in_menu_bar":true}"#).unwrap();
    }
    for step in steps {
        if let Step::SavedHubs(names) = step {
            write_saved_hubs(&hub.paths.data_dir, names);
            break;
        }
    }
    let hub = if client_six {
        hub.with_direct(started.connector_as(THIS_MAC))
    } else if steps.iter().any(|s| matches!(s, Step::ClientSeven)) {
        hub.with_direct(started.connector_with_seven())
    } else {
        hub.with_direct(started.connector_with_seven_as(THIS_MAC))
    };
    (hub, Some(started))
}

#[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
pub(super) fn open(
    build_hub: Option<fn() -> TestHub>,
    steps: &[Step],
    wide: bool,
    text_system: &Arc<dyn PlatformTextSystem>,
) -> (tempfile::TempDir, Driver) {
    let dir = tempfile::Builder::new().prefix("gallery-").tempdir().unwrap();
    let client_six = steps.iter().any(|s| matches!(s, Step::ClientSix));
    let runtime = client_dial::ClientRuntime::new("gallery-client").unwrap();
    let (hub, live_hub) = connect(runtime.handle(), dir.path(), build_hub, steps, client_six);
    let mut cx = HeadlessAppContext::with_platform(
        text_system.clone(),
        Arc::new(desktop::Assets),
        gpui_kit::platform::current_headless_renderer,
    );
    // The hub answers on real threads, which the scheduler otherwise reports as nondeterminism.
    cx.allow_parking();
    cx.update(gpui_kit::init);
    // Nothing moves, so a mark holds still and anything else, such as a dialog's entrance, shows as it ends. The time
    // holds still too, so how long something took or how long ago it was is the same on every run.
    cx.update(|cx| {
        look::hold_still(test_hub::NOW_MS, cx);
        desktop::app::the_device_name_is("Ada’s MacBook Air", cx);
    });
    // The app loads the highlighter on a separate thread, and draws code plain until it has, so load it first for
    // a picture of the app once it's ready.
    look::preload_highlighting();
    let checkout = steps.iter().find_map(|step| {
        let Step::Checkout(note) = step else { return None };
        Some(desktop::checkout::Checkout::new("/w/aspen".into(), Some((*note).into())))
    });
    let told = hub.clone();
    let opening = cx.update(|cx| desktop::open_main_window(hub, checkout, desktop::Opens::InItsUsualPlace, cx));
    let (handle, view) = cx.foreground_executor().block_test(opening).unwrap();
    // Scrollbars hold visible for 2 s by the wall clock after a scroll; zeroing the idle hold keeps still captures
    // free of transient scrollbars without waiting out the real clock.
    cx.update(|cx| {
        let scrollbar = &mut cx.global_mut::<gpui_kit::base::Theme>().scrollbar;
        let motion = scrollbar.motion().with_idle(Duration::ZERO);
        *scrollbar = scrollbar.clone().with_motion(motion);
    });
    let mut app =
        Driver { cx, handle, view, dir: dir.path().to_path_buf(), hub: told, live_hub, client_six, _runtime: runtime };
    if wide {
        app.set_width(px(frame::WIDE));
    }
    app.wait("the app to finish connecting", |view, _| {
        let linking = view.linking();
        if build_hub.is_none() {
            return !matches!(linking, Linking::Connecting);
        }
        match linking {
            Linking::Connecting => false,
            Linking::Ready => true,
            Linking::Failed(error) => panic!("the app could not connect to the fake hub: {error:?}"),
            Linking::Stopped(stopped) => panic!("the app found the fake hub stopped: {stopped:?}"),
        }
    });
    (dir, app)
}

/// Puts this Mac's voice's files in `data_dir`, empty but as big as they say they are, so a chat whose conversation is
/// on it reads nothing from Hugging Face.
#[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
fn this_mac(data_dir: &Path) {
    let voice = conversation::FILES.dir(&data_dir.join("speaking").join("phonon"));
    std::fs::create_dir_all(&voice).unwrap();
    for file in conversation::FILES.files {
        std::fs::File::create(voice.join(file.path)).unwrap().set_len(file.size_bytes).unwrap();
    }
}

/// Saves each of `names` as a paired hub.
#[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
fn write_saved_hubs(data_dir: &Path, names: &[&str]) {
    let entries: Vec<_> = names
        .iter()
        .enumerate()
        .map(|(ix, name)| {
            let byte = u8::try_from(ix + 1).unwrap_or(1);
            serde_json::to_value(client_dial::PairedHub {
                hub_name: (*name).to_string(),
                hub_key: format!("{byte:02x}").repeat(32).into(),
                relay: Some("https://usw1.relay.getroundhouse.dev/".to_string()),
                direct: Vec::new(),
            })
            .unwrap()
        })
        .collect();
    let json = serde_json::json!({ "hubs": entries });
    std::fs::write(data_dir.join("settings.json"), serde_json::to_vec(&json).unwrap()).unwrap();
}

impl Driver {
    /// A headless window has no edge to drag, so it's resized, then told so, as the platform's resize callback would.
    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    pub(super) fn set_width(&mut self, width: Pixels) {
        self.cx
            .update_window(self.handle, |_, window, cx| {
                window.resize(size(width, window.viewport_size().height));
                window.bounds_changed(cx);
            })
            .unwrap();
    }

    /// Closes the window before the hub goes, so the app doesn't see it go and try to reconnect.
    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    pub(super) fn close(mut self) {
        self.cx.update_window(self.handle, |_, window, _| window.remove_window()).unwrap();
        self.cx.run_until_parked();
    }
}
