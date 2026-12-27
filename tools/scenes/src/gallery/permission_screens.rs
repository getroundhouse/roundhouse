use desktop::{Permission, Standing};
use protocol::client::machines::{MacHubStart, MacPermission, MacPermissions};
use test_hub::TestHub;

use super::frame::Frame;
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::scenarios;

const SELECT: Step = Step::Select(FOCUS);
const MENU: Step = Step::KeepInMenuBar;
const STUDIO: Step = Step::OnAPairedHub("Mac Studio");
const OPEN: Step = Step::OpenSettings;
const PAGE: Step = Step::Click("settings-page-hub-permissions");

/// One of each way a row can stand that has something to fix, beside those allowed.
const APPS_OWN: Step = Step::Permissions(&[
    (Permission::Notifications, Standing::Allowed),
    (Permission::Microphone, Standing::Allowed),
    (Permission::InputMonitoring, Standing::NotAsked),
    (Permission::ControlOtherApps, Standing::Off),
]);
const BACKGROUND_OFF: Step = Step::Permissions(&[(Permission::Background, Standing::Off)]);
const BACKGROUND_ALLOWED: Step = Step::Permissions(&[(Permission::Background, Standing::Allowed)]);

const fn page(name: &'static str, hub: fn() -> TestHub, steps: &'static [Step]) -> Screen {
    Screen { name, hub: Some(hub), frame: Frame::Layout, steps }
}

pub(super) const SCREENS: &[Screen] = &[
    page(
        "settings-permissions",
        scenarios::device,
        &[SELECT, MENU, APPS_OWN, OPEN, Step::Click("settings-page-permissions")],
    ),
    page(
        "settings-hub-permissions",
        || started_by_the_app(MacPermission::Off),
        &[SELECT, MENU, BACKGROUND_OFF, OPEN, PAGE],
    ),
    page(
        "settings-hub-permissions-allowed",
        || started_by_the_app(MacPermission::Allowed),
        &[SELECT, MENU, BACKGROUND_ALLOWED, OPEN, PAGE],
    ),
    page("settings-hub-permissions-studio", || service(MacPermission::Off), &[SELECT, STUDIO, OPEN, PAGE]),
    page("settings-hub-permissions-studio-allowed", || service(MacPermission::Allowed), &[SELECT, STUDIO, OPEN, PAGE]),
];

fn started_by_the_app(each: MacPermission) -> TestHub {
    on_a_mac(scenarios::device(), MacHubStart::Launcher, each)
}

fn service(each: MacPermission) -> TestHub {
    on_a_mac(scenarios::updates_itself(), MacHubStart::Service, each)
}

fn on_a_mac(hub: TestHub, started: MacHubStart, each: MacPermission) -> TestHub {
    hub.update_hub_settings(|settings| settings.computer_on = Some(true));
    let said = MacPermissions { started, full_disk_access: each, screen_recording: each, control_other_apps: each };
    hub.wire().respond_seven("Machines.permissions", Some(said));
    hub
}
