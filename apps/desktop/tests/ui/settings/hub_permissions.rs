#![cfg(test)]

use gpui_kit::{ClipboardItem, TestAppContext};
use protocol::client::system_permissions::{MacOsHubStart, MacOsPermission, MacOsPermissions, SystemPermissions};
use protocol::paths::MAC_SERVICE_LAUNCHER;
use test_hub::TestHub;

use super::open_settings;
use crate::support::Ui;

const FOLLOWED: &str = "Hub.system_permissions";
#[cfg(target_os = "macos")]
const REFRESHED: &str = "Hub.refresh_system_permissions";
const PAGE: &str = "settings-page-hub-permissions";
const FULL_DISK_ACCESS: &str = "full-disk-access";
const SCREEN_RECORDING: &str = "screen-recording";
const CONTROL_OTHER_APPS: &str = "agents-control-other-apps";
const LOCAL_NETWORK: &str = "local-network";

fn on_a_mac(started: MacOsHubStart, each: MacOsPermission) -> SystemPermissions {
    SystemPermissions::MacOs(MacOsPermissions {
        started,
        full_disk_access: each,
        screen_recording: each,
        control_other_apps: each,
    })
}

fn button(id: &str) -> String {
    format!("settings-permission-{id}")
}

fn says(ui: &mut Ui<'_>, id: &str) -> Option<String> {
    ui.label(format!("settings-permission-{id}-says"))
}

fn where_to_go(ui: &mut Ui<'_>, id: &str) -> Option<String> {
    ui.label(format!("settings-permission-{id}-where"))
}

/// Only an app on a Mac has a hub on the same Mac, whose System Settings it can open.
#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn a_row_says_where_to_allow_it_and_soon_says_its_allowed_with_the_window_left_alone(cx: &mut TestAppContext) {
    use std::time::Duration;

    use desktop::{AgentPermission, ListedApp, Permission, Standing};

    /// Longer than the app waits before it asks again.
    const AGAIN: Duration = Duration::from_secs(4);

    cx.update(|cx| desktop::last_input::last_input_was(Some(Duration::ZERO), cx));
    let hub = TestHub::new();
    hub.update_hub_settings(|settings| settings.computer_on = Some(true));
    hub.hub().say_of_system_permissions(Some(on_a_mac(MacOsHubStart::Launcher, MacOsPermission::Off)));
    let mut ui = Ui::open_on(cx, &hub);
    ui.cx.update(|cx| desktop::set_permission(Permission::Background, Standing::Allowed, cx));
    open_settings(&mut ui);
    assert_eq!(hub.asked().count(REFRESHED), 0, "nothing is checked until the page shows");
    ui.click(PAGE);
    ui.wait("a check for the visit", |_| hub.asked().count(REFRESHED) == 1);

    ui.wait("the app's own reading", |ui| says(ui, "background").as_deref() == Some("Allowed"));
    // The switch that adds this row arrives separately from the Mac's permissions.
    ui.wait("the hub's Computer use switch", |ui| says(ui, CONTROL_OTHER_APPS).is_some());
    for (id, app) in [
        (FULL_DISK_ACCESS, "choose Roundhouse, then"),
        (SCREEN_RECORDING, "turn on Roundhouse."),
        (CONTROL_OTHER_APPS, "choose Roundhouse Hub under"),
    ] {
        assert_eq!(says(&mut ui, id).as_deref(), Some("Off"));
        let said = where_to_go(&mut ui, id).unwrap();
        assert!(said.starts_with("Go to System Settings → Privacy & Security → ") && said.contains(app), "{said}");
        ui.click(button(id));
    }
    assert_eq!(says(&mut ui, LOCAL_NETWORK), None, "macOS doesn't say");
    assert_eq!(
        ui.cx.read(desktop::agent_permissions_opened),
        [
            (AgentPermission::FullDiskAccess, ListedApp::Roundhouse),
            (AgentPermission::ScreenRecording, ListedApp::Roundhouse),
            (AgentPermission::ControlOtherApps, ListedApp::RoundhouseHub),
        ]
    );

    ui.cx.executor().advance_clock(AGAIN);
    ui.wait("the hub to be asked again", |_| hub.asked().count(REFRESHED) == 2);
    assert_eq!(says(&mut ui, FULL_DISK_ACCESS).as_deref(), Some("Off"), "the last answer stays until the next");
    hub.hub().say_of_system_permissions(Some(on_a_mac(MacOsHubStart::Launcher, MacOsPermission::Allowed)));

    ui.wait("each to be allowed", |ui| says(ui, FULL_DISK_ACCESS).as_deref() == Some("Allowed"));
    for id in [FULL_DISK_ACCESS, SCREEN_RECORDING, CONTROL_OTHER_APPS] {
        assert_eq!(where_to_go(&mut ui, id), None);
        assert!(!ui.has(button(id)), "nothing is left to fix");
    }
    assert!(where_to_go(&mut ui, LOCAL_NETWORK).is_some() && ui.has(button(LOCAL_NETWORK)));

    ui.click("settings-page-hub-general");
    let asked = hub.asked().count(REFRESHED);
    ui.cx.executor().advance_clock(AGAIN * 2);
    ui.cx.run_until_parked();
    assert_eq!(hub.asked().count(REFRESHED), asked, "nothing is asked once the page is left");
}

#[gpui_kit::test]
fn another_macs_rows_only_say_where_to_go_there(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    hub.hub().say_of_system_permissions(Some(on_a_mac(MacOsHubStart::Service, MacOsPermission::Off)));
    let mut ui = Ui::open_on(cx, &hub);
    ui.as_if_paired_with("Mac Studio");
    open_settings(&mut ui);
    ui.wait("the hub to say it's on a Mac", |ui| ui.has(PAGE));
    ui.click(PAGE);

    for id in [FULL_DISK_ACCESS, SCREEN_RECORDING, LOCAL_NETWORK] {
        let said = where_to_go(&mut ui, id).unwrap();
        assert!(said.starts_with("On Mac Studio, go to "), "{said}");
        assert!(!ui.has(button(id)), "this app can't open System Settings there");
    }
    for id in [FULL_DISK_ACCESS, SCREEN_RECORDING] {
        ui.cx.write_to_clipboard(ClipboardItem::new_string(String::new()));
        ui.click(format!("settings-permission-{id}-copy"));
        let copied = ui.cx.read_from_clipboard().and_then(|item| item.text());
        assert_eq!(copied.as_deref(), Some(MAC_SERVICE_LAUNCHER));
    }
    assert_eq!(says(&mut ui, CONTROL_OTHER_APPS), None, "Computer use is off");
    assert_eq!(says(&mut ui, "background"), None, "the app doesn't start this hub");
}

/// So no row moves the others down a moment after Settings opens.
#[gpui_kit::test]
fn the_pages_only_some_hubs_have_are_there_as_settings_opens(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    hub.hub().say_of_system_permissions(Some(on_a_mac(MacOsHubStart::Service, MacOsPermission::Off)));
    let mut ui = Ui::open_on(cx, &hub);
    let _held = [FOLLOWED, "RoundhouseLink.public_address"].map(|read| hub.wire().hold_seven_requests(read));

    open_settings(&mut ui);

    assert!(ui.has(PAGE) && ui.has("settings-page-roundhouse-link"));
}

/// As a system added to the protocol after this app reads.
#[gpui_kit::test]
fn a_system_this_app_doesnt_know_has_no_page(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    hub.hub().say_of_system_permissions(Some(SystemPermissions::Unknown));
    let mut ui = Ui::open_on(cx, &hub);

    open_settings(&mut ui);

    assert!(!ui.has(PAGE));
}

#[gpui_kit::test]
fn a_hub_that_isnt_on_a_mac_or_is_too_old_to_say_has_no_page(cx: &mut TestAppContext) {
    for too_old in [false, true] {
        let hub = TestHub::new();
        if too_old {
            hub.hub().say_of_system_permissions(Some(on_a_mac(MacOsHubStart::Service, MacOsPermission::Off)));
            hub.wire().omit_seven(FOLLOWED);
        }
        let mut ui = Ui::open_on(cx, &hub);
        open_settings(&mut ui);
        ui.cx.run_until_parked();

        assert!(!ui.has(PAGE));
    }
}
