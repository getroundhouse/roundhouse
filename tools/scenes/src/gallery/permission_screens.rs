use desktop::{Permission, Standing};
use protocol::client::system_permissions::{MacOsHubStart, MacOsPermission, MacOsPermissions, SystemPermissions};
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
        || started_by_the_app(MacOsPermission::Off),
        &[SELECT, MENU, BACKGROUND_OFF, OPEN, PAGE],
    ),
    page(
        "settings-hub-permissions-allowed",
        || started_by_the_app(MacOsPermission::Allowed),
        &[SELECT, MENU, BACKGROUND_ALLOWED, OPEN, PAGE],
    ),
    page("settings-hub-permissions-studio", || service(MacOsPermission::Off), &[SELECT, STUDIO, OPEN, PAGE]),
    page(
        "settings-hub-permissions-studio-allowed",
        || service(MacOsPermission::Allowed),
        &[SELECT, STUDIO, OPEN, PAGE],
    ),
];

fn started_by_the_app(each: MacOsPermission) -> TestHub {
    on_a_mac(scenarios::device(), MacOsHubStart::Launcher, each)
}

fn service(each: MacOsPermission) -> TestHub {
    on_a_mac(scenarios::updates_itself(), MacOsHubStart::Service, each)
}

fn on_a_mac(hub: TestHub, started: MacOsHubStart, each: MacOsPermission) -> TestHub {
    hub.update_hub_settings(|settings| settings.computer_on = Some(true));
    let said = MacOsPermissions { started, full_disk_access: each, screen_recording: each, control_other_apps: each };
    hub.hub().say_of_system_permissions(Some(SystemPermissions::MacOs(said)));
    hub
}
