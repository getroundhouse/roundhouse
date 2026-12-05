#![cfg(test)]

use look::Region;
use protocol::model::{WorkspaceId, WorkspaceStatus};

use super::frame::{Frame, Part};
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::{titled, unread_titled, with_lines};
use client_core::fake_hub::World;

const HOME: Frame = Frame::Exactly(Part::Region(Region::Home), &[]);

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "home-unread",
        spec: "home.md, unconfirmed",
        world: Some(|| with_lines(unread_titled())),
        frame: HOME,
        steps: &[Step::Select(FOCUS), Step::Click("home")],
    },
    Screen {
        name: "home-archived",
        spec: "home.md#archived-workspaces-are-listed-on-home-and-nowhere-else-once-you-choose-to-show-them-and-clicking-one-brings-it-back, unconfirmed",
        world: Some(|| with_lines(titled())),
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
        spec: "home.md, unconfirmed",
        world: Some(|| with_lines(titled())),
        frame: HOME,
        // The search has the keys while Home shows.
        steps: &[Step::Select(FOCUS), Step::Click("home"), Step::Type("fix")],
    },
    Screen {
        name: "home-archiving",
        spec: "home.md#a-row-s-button-archives-its-workspace-and-home-stays-showing, unconfirmed",
        world: Some(archiving),
        frame: HOME,
        steps: &[Step::Select(FOCUS), Step::Click("home")],
    },
];

fn archiving() -> World {
    let mut world = with_lines(titled());
    world.workspace_mut(&WorkspaceId::from("ws-1")).status = WorkspaceStatus::Archiving;
    world
}
