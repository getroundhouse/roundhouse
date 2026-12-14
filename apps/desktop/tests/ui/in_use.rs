//! What the app tells each hub it has shown of whether someone could be working in it, which holds back a hub that
//! updates itself.

#![cfg(test)]

use std::path::Path;
use std::time::Duration;

use client_dial::PairedHub;
use desktop::last_input::last_input_was;
use gpui_kit::TestAppContext;
use test_hub::TestHub;

use crate::support::{Ui, direct_source};

const THIS_MACHINE: &str = if cfg!(target_os = "macos") { "This Mac" } else { "This computer" };
const STUDIO: &str = "Studio";

/// Saved as paired with no address to reach it at, so choosing it shows it without connecting to anything.
fn save_an_unreachable_hub(data_dir: &Path) {
    let studio =
        PairedHub { hub_name: STUDIO.into(), hub_key: "ab".repeat(32).into(), relay: None, direct: Vec::new() };
    let settings = serde_json::json!({ "hubs": [studio] });
    std::fs::write(data_dir.join("settings.json"), serde_json::to_vec(&settings).unwrap()).unwrap();
}

/// So a hub the app showed earlier can update while someone works on another.
#[gpui_kit::test]
fn only_the_hub_on_screen_hears_that_the_app_is_in_use(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let asked = hub.asked();
    let said = || asked.last("client_in_use")?.get("in_use")?.as_bool();
    let (_dir, source) = direct_source(&hub);
    save_an_unreachable_hub(&source.paths.data_dir);
    let mut ui = Ui::open_on_source(cx, source);
    ui.cx.update(|cx| last_input_was(Some(Duration::from_secs(1)), cx));

    ui.click("hub-switcher");
    ui.click_menu_item(STUDIO);
    ui.wait("this computer's hub to hear it isn't on screen", |_| said() == Some(false));
    ui.click("hub-switcher");
    ui.click_menu_item(THIS_MACHINE);
    ui.wait("this computer's hub to hear it's on screen again", |_| said() == Some(true));
}
