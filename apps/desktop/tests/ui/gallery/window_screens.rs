#![cfg(test)]

use look::Region;

use super::frame::{Frame, Part};
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::conversation;

/// The window's buttons and what's under them at the strip's right end. A Mac has neither of Windows' icon fonts, so
/// they show the kit's icons.
const BUTTONS: Frame = Frame::Exactly(Part::Region(Region::WindowButtons), &[]);

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "windows-buttons",
        spec: "window/windows-buttons.md#the-window-s-buttons-look-as-windows-draws-its-windows-buttons, unconfirmed",
        world: Some(conversation),
        frame: BUTTONS,
        steps: &[Step::Select(FOCUS), Step::OnWindows, Step::MoveAway],
    },
    Screen {
        name: "windows-buttons-inactive",
        spec: "window/windows-buttons.md#the-window-s-buttons-look-as-windows-draws-its-windows-buttons, unconfirmed",
        world: Some(conversation),
        frame: BUTTONS,
        steps: &[Step::Select(FOCUS), Step::OnWindows, Step::MoveAway, Step::AnotherWindowInFront],
    },
    Screen {
        name: "windows-buttons-close",
        spec: "window/windows-buttons.md#the-window-s-buttons-look-as-windows-draws-its-windows-buttons, unconfirmed",
        world: Some(conversation),
        frame: BUTTONS,
        steps: &[Step::Select(FOCUS), Step::OnWindows, Step::Point("window-close")],
    },
];
