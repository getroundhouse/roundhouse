use gpui_kit::px;

use super::frame::Frame;
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::providers_project_account;

const SEVEN: Step = Step::ClientSeven;
const SELECT: Step = Step::Select(FOCUS);
const STUDIO: Step = Step::OnAPairedHub("Mac Studio");
const OPEN: Step = Step::OpenSettings;
const PROVIDERS: Step = Step::Click("settings-page-providers");
const LOCAL: Step = Step::Click("provider-local");
const READY: Step = Step::WaitFor("change-folder");
const EDIT: Step = Step::Click("change-folder");
const DRIVE: Step = Step::Type("/Volumes/Workshop/roundhouse");
const SAVE: Step = Step::Click("save-storage");
const SAVED: Step = Step::WaitFor("local-custom-folder");

const fn local(name: &'static str, frame: Frame, steps: &'static [Step]) -> Screen {
    Screen { name, hub: Some(providers_project_account), frame, steps }
}

pub(super) const SCREENS: &[Screen] = &[
    local("settings-storage-default", Frame::Layout, &[SEVEN, SELECT, OPEN, PROVIDERS, LOCAL, READY]),
    local("settings-storage-browse", Frame::Dialog, &[SEVEN, SELECT, OPEN, PROVIDERS, LOCAL, READY, EDIT, DRIVE]),
    local(
        "settings-storage-paired",
        Frame::Dialog,
        &[SEVEN, SELECT, STUDIO, OPEN, PROVIDERS, LOCAL, READY, EDIT, DRIVE],
    ),
    local(
        "settings-storage",
        Frame::Layout,
        &[SEVEN, SELECT, STUDIO, OPEN, PROVIDERS, LOCAL, READY, EDIT, DRIVE, SAVE, SAVED],
    ),
    local(
        "settings-storage-narrow",
        Frame::Layout,
        &[
            SEVEN,
            SELECT,
            OPEN,
            PROVIDERS,
            LOCAL,
            READY,
            EDIT,
            Step::Type("/Volumes/Workshop/Engineering/Development/roundhouse"),
            SAVE,
            SAVED,
            Step::WindowWidth(px(860.0)),
        ],
    ),
];
