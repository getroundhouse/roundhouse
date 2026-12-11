use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use client_core::fake_hub;
use desktop::app::Linking;
use gpui_kit::{HeadlessAppContext, PlatformTextSystem, px, size};

use super::Driver;
use crate::gallery::frame;
use crate::support::{Served, hub_source};

/// A world puts a chat's conversation on it to have it here.
pub(crate) const THIS_MAC: &str = "this-mac";

pub(super) fn open(
    world: Option<fn() -> fake_hub::World>,
    wide: bool,
    text_system: &Arc<dyn PlatformTextSystem>,
) -> (tempfile::TempDir, Driver) {
    // Under /tmp because of the socket path limit.
    let dir = tempfile::Builder::new().prefix("gallery-").tempdir_in("/tmp").unwrap();
    let hub = hub_source(dir.path());
    let mut worktree_texts = None;
    let serving = world.map(|world| {
        std::fs::create_dir_all(&hub.paths.data_dir).unwrap();
        this_mac(&hub.paths.data_dir);
        let built = world();
        worktree_texts = Some(built.worktree_texts.clone());
        if !built.saved_hubs.is_empty() {
            write_saved_hubs(&hub.paths.data_dir, &built.saved_hubs);
        }
        Served::at(&hub.paths, dir.path(), built)
    });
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
        look::hold_still(fake_hub::NOW_MS, cx);
        desktop::app::the_device_name_is("Ada’s MacBook Air", cx);
    });
    // The app loads the highlighter on a separate thread, and draws code plain until it has, so load it first for
    // a picture of the app once it's ready.
    look::preload_highlighting();
    // As people see it, so no checkout.
    let told = hub.clone();
    let opening = cx.update(|cx| desktop::open_main_window(hub, None, desktop::Opens::InItsUsualPlace, cx));
    let (handle, view) = cx.foreground_executor().block_test(opening).unwrap();
    // Scrollbars hold visible for 2 s by the wall clock after a scroll; zeroing the idle hold keeps still captures
    // free of transient scrollbars without waiting out the real clock.
    cx.update(|cx| {
        let scrollbar = &mut cx.global_mut::<gpui_kit::base::Theme>().scrollbar;
        let motion = scrollbar.motion().with_idle(Duration::ZERO);
        *scrollbar = scrollbar.clone().with_motion(motion);
    });
    let mut app =
        Driver { cx, handle, view, dir: dir.path().to_path_buf(), hub: told, _serving: serving, worktree_texts };
    if wide {
        app.widen();
    }
    app.wait("the app to finish connecting", |view, _| {
        let linking = view.linking();
        if world.is_none() {
            return !matches!(linking, Linking::Connecting);
        }
        match linking {
            Linking::Connecting => false,
            Linking::Ready => true,
            Linking::Failed(error) => panic!("the app could not connect to the fake hub: {error:?}"),
            Linking::AcrossABreak(status) => {
                panic!("the fake hub speaks incompatible protocol version {}", status.protocol_version)
            }
            Linking::Stopped(stopped) => panic!("the app found the fake hub stopped: {stopped:?}"),
        }
    });
    (dir, app)
}

/// Makes `data_dir` this Mac's, with its voice's files here, empty but as big as they say they are, so a chat whose
/// conversation is on it reads nothing from Hugging Face.
fn this_mac(data_dir: &Path) {
    std::fs::write(data_dir.join("device-id"), THIS_MAC).unwrap();
    let voice = conversation::FILES.dir(&data_dir.join("speaking").join("phonon"));
    std::fs::create_dir_all(&voice).unwrap();
    for file in conversation::FILES.files {
        std::fs::File::create(voice.join(file.path)).unwrap().set_len(file.size_bytes).unwrap();
    }
}

/// Saves each of `names` as a paired hub.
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
    fn widen(&mut self) {
        self.cx
            .update_window(self.handle, |_, window, cx| {
                window.resize(size(px(frame::WIDE), window.viewport_size().height));
                window.bounds_changed(cx);
            })
            .unwrap();
    }
}
