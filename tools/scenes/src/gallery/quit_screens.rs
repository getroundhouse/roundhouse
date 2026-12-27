use desktop::{Permission, Standing};
use test_hub::{HubBuild, TestHub};

use super::frame::Frame;
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::{scenarios, streaming_on};

const SELECT: Step = Step::Select(FOCUS);
const READY: Step = Step::UpdateReady("1.0.1");
const MENU: Step = Step::KeepInMenuBar;
const LEAVE: Step = Step::QuitFromMenuBar;
const ASKED: Step = Step::WaitFor("quit-act");
const OFF: Step = Step::Permissions(&[(Permission::Background, Standing::Off)]);
const ALLOWED: Step = Step::Permissions(&[(Permission::Background, Standing::Allowed)]);

/// One of each way a row can stand that has something to fix, beside those allowed.
const PERMISSIONS: &[(desktop::Permission, desktop::Standing)] = &[
    (desktop::Permission::Notifications, desktop::Standing::Allowed),
    (desktop::Permission::FullDiskAccess, desktop::Standing::Off),
    (desktop::Permission::ScreenRecording, desktop::Standing::Off),
    (desktop::Permission::Microphone, desktop::Standing::Allowed),
    (desktop::Permission::InputMonitoring, desktop::Standing::NotAsked),
    (desktop::Permission::Accessibility, desktop::Standing::Allowed),
];

fn working() -> TestHub {
    streaming_on(TestHub::builder().build_info(HubBuild::on_demand()).build())
}

const fn quitting(name: &'static str, steps: &'static [Step]) -> Screen {
    Screen { name, hub: Some(working), frame: Frame::Dialog, steps }
}

const fn permissions(name: &'static str, steps: &'static [Step]) -> Screen {
    Screen { name, hub: Some(scenarios::device), frame: Frame::Layout, steps }
}

const OTHER: Step = Step::Permissions(PERMISSIONS);
const PAGE: Step = Step::Click("settings-page-permissions");

pub(super) const SCREENS: &[Screen] = &[
    quitting("quit-menu-allowed", &[SELECT, READY, MENU, ALLOWED, LEAVE, ASKED]),
    quitting("quit-menu-off", &[SELECT, READY, MENU, OFF, LEAVE, ASKED]),
    quitting("quit-menu-stop", &[SELECT, READY, MENU, OFF, LEAVE, ASKED, Step::Click("quit-stop-hub"), Step::MoveAway]),
    quitting("quit-background-off", &[SELECT, READY, OFF, Step::Quit, ASKED]),
    quitting("update-background-off", &[SELECT, READY, OFF, Step::Click("restart-to-update"), ASKED]),
    permissions("settings-permissions", &[SELECT, MENU, OTHER, OFF, Step::OpenSettings, PAGE]),
    permissions("settings-permissions-allowed", &[SELECT, MENU, OTHER, ALLOWED, Step::OpenSettings, PAGE]),
];
