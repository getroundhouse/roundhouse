#![cfg(test)]

use look::Region;
use test_hub::TestHub;

use super::frame::{Frame, Part};
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::titled;

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "button-hovered",
        hub: Some(titled),
        frame: Frame::Exactly(Part::Region(Region::Header), &[]),
        steps: &[Step::Select(FOCUS), Step::Point("toggle-diff")],
    },
    // About the pane, which no region marks on its own, so it's the whole window, as the window before there's a
    // project is.
    Screen { name: "start-a-workspace", hub: Some(projects_only), frame: Frame::Layout, steps: &[] },
];

fn projects_only() -> TestHub {
    let hub = TestHub::new();
    hub.project("roundhouse");
    hub.project("signal-box");
    hub
}
