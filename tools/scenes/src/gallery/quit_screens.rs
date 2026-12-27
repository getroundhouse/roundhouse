use desktop::{Permission, Standing};
use test_hub::{HubBuild, TestHub};

use super::frame::Frame;
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::streaming_on;

const SELECT: Step = Step::Select(FOCUS);
const READY: Step = Step::UpdateReady("1.0.1");
const MENU: Step = Step::KeepInMenuBar;
const LEAVE: Step = Step::QuitFromMenuBar;
const ASKED: Step = Step::WaitFor("quit-act");
const OFF: Step = Step::Permissions(&[(Permission::Background, Standing::Off)]);
const ALLOWED: Step = Step::Permissions(&[(Permission::Background, Standing::Allowed)]);

fn working() -> TestHub {
    streaming_on(TestHub::builder().build_info(HubBuild::on_demand()).build())
}

const fn quitting(name: &'static str, steps: &'static [Step]) -> Screen {
    Screen { name, hub: Some(working), frame: Frame::Dialog, steps }
}

pub(super) const SCREENS: &[Screen] = &[
    quitting("quit-menu-allowed", &[SELECT, READY, MENU, ALLOWED, LEAVE, ASKED]),
    quitting("quit-menu-off", &[SELECT, READY, MENU, OFF, LEAVE, ASKED]),
    quitting("quit-menu-stop", &[SELECT, READY, MENU, OFF, LEAVE, ASKED, Step::Click("quit-stop-hub"), Step::MoveAway]),
    quitting("quit-background-off", &[SELECT, READY, OFF, Step::Quit, ASKED]),
    quitting("update-background-off", &[SELECT, READY, OFF, Step::Click("restart-to-update"), ASKED]),
];
