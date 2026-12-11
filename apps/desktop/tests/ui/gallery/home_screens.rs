#![cfg(test)]

use look::Region;
use protocol::model::{WorkspaceId, WorkspaceStatus};
use test_hub::TestHub;

use super::frame::{Frame, Part};
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::{titled, unread_titled, with_lines};

const HOME: Frame = Frame::Exactly(Part::Region(Region::Home), &[]);

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "home-unread",
        hub: Some(|| with_lines(unread_titled())),
        frame: HOME,
        steps: &[Step::Select(FOCUS), Step::Click("home")],
    },
    Screen {
        name: "home-archived",
        hub: Some(|| with_lines(titled())),
        frame: HOME,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("home"),
            Step::Click("home-archived"),
            Step::ClickItem("Showing all"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "home-search",
        hub: Some(|| with_lines(titled())),
        frame: HOME,
        // The search has the keys while Home shows.
        steps: &[Step::Select(FOCUS), Step::Click("home"), Step::Type("fix")],
    },
    Screen {
        name: "home-archiving",
        hub: Some(archiving),
        frame: HOME,
        steps: &[Step::Select(FOCUS), Step::Click("home")],
    },
];

fn archiving() -> TestHub {
    let hub = with_lines(titled());
    hub.update_workspace(&WorkspaceId::from("ws-1"), |w| w.status = WorkspaceStatus::Archiving);
    hub
}
