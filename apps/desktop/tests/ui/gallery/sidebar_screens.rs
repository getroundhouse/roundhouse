#![cfg(test)]

use gpui_kit::px;
use protocol::model::Seq;

use super::frame::{Frame, SIDEBAR, SIDEBAR_MENU, TABS, TABS_MENU};
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::{archiving, conversation, unread, unread_titled, with_lines};
use client_core::fake_hub::{PairingWorld, World};

const DRAFT: &str = "Keep the badge at its own width";
const SAMPLE_PAIR_LINK: &str = "roundhouse://pair?v=1&name=Mac%20Studio&key=5f2d8c41a7e93b06d4c1f8a2e7b35c90d6a14e8f2b7c03d95e61a4f8c2d7b930&relay=https:%2F%2Fusw1.relay.getroundhouse.dev%2F&code=9f3k-7m2p";

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "sidebar-on-home",
        spec: "sidebar.md, unconfirmed",
        world: Some(|| with_lines(conversation())),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS), Step::Type(DRAFT), Step::Click("home"), Step::MoveAway],
    },
    Screen {
        name: "sort-menu",
        spec: "sidebar/order.md, unconfirmed",
        world: Some(conversation),
        frame: SIDEBAR_MENU,
        steps: &[Step::Select(FOCUS), Step::Point("workspaces-heading"), Step::Click("sort-workspaces")],
    },
    Screen {
        name: "sidebar-edge",
        spec: "sidebar/hiding-and-widening.md, unconfirmed",
        world: Some(conversation),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS), Step::Point("left-sidebar-edge")],
    },
    Screen {
        name: "row-end",
        spec: "sidebar/rows.md, unconfirmed",
        world: Some(expiring),
        frame: SIDEBAR,
        // Typed in the screen's own workspace, the fourth, which is then left for another, so its row has a pencil.
        steps: &[Step::Select(FOCUS), Step::Type(DRAFT), Step::Select("alder"), Step::Point("workspace-ws-4")],
    },
    Screen {
        name: "project-collapsed",
        spec: "sidebar/collapsed-projects.md, unconfirmed",
        world: Some(conversation),
        // The first project is collapsed, with a workspace that has a reply nobody has read, and the pointer is left
        // on the second project's row.
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS), Step::Click("project-repo-1"), Step::Point("project-repo-2")],
    },
    Screen {
        name: "project-dragged",
        spec: "sidebar/order.md, unconfirmed",
        world: Some(conversation),
        // The first project is held partway down over the second, not yet past half of it, so its own place is
        // still empty and the second hasn't moved.
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS), Step::Drag("project-repo-1", px(54.))],
    },
    Screen {
        name: "hub-switcher-menu",
        spec: "sidebar/hub-switcher.md, unconfirmed",
        world: Some(with_saved_hub),
        frame: SIDEBAR_MENU,
        steps: &[Step::Select(FOCUS), Step::Click("hub-switcher"), Step::MoveAway],
    },
    Screen {
        name: "connect-hub",
        spec: "sidebar/hub-switcher.md, unconfirmed",
        world: Some(conversation),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("hub-switcher"),
            Step::ClickItem("Connect another hub…"),
            Step::WaitFor("connect-hub-dialog"),
            Step::Type(SAMPLE_PAIR_LINK),
            Step::WaitFor("pair-link-device-name"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "pair-device",
        spec: "sidebar/hub-switcher.md, unconfirmed",
        world: Some(pairing_waiting),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("hub-switcher"),
            Step::ClickItem("Pair a device with this Mac…"),
            Step::WaitFor("pairing-link-text"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "pair-device-paired",
        spec: "sidebar/hub-switcher.md#pair-a-device-with-this-mac-makes-a-link-that-another-device-pairs-with-to-reach-this-mac-s-hub, unconfirmed",
        world: Some(pairing_connected),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("hub-switcher"),
            Step::ClickItem("Pair a device with this Mac…"),
            Step::WaitFor("paired-device-card"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "unread",
        spec: "sidebar/unread.md, unconfirmed",
        world: Some(|| with_lines(unread())),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "unread-tab",
        spec: "sidebar/unread.md, unconfirmed",
        world: Some(unread),
        frame: TABS,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "workspace-menu",
        spec: "sidebar/archiving.md#right-clicking-a-workspace-s-row-opens-a-menu-that-ends-with-archive, unconfirmed",
        world: Some(unread_titled),
        // The screen's own workspace, the fourth, whose other chat has a reply nobody has read.
        frame: SIDEBAR_MENU,
        steps: &[Step::Select(FOCUS), Step::RightClick("workspace-ws-4")],
    },
    Screen {
        name: "chat-menu",
        spec: "sidebar/unread.md#right-clicking-a-chat-s-tab-or-a-workspace-s-row-opens-a-menu-that-marks-it-read-or-unread-again, unconfirmed",
        world: Some(unread),
        // The tab of the screen's other chat, the seventh made, which has a reply nobody has read.
        frame: TABS_MENU,
        steps: &[Step::Select(FOCUS), Step::RightClick("chat-chat-7")],
    },
    Screen {
        name: "archive-button",
        spec: "sidebar/archiving.md, unconfirmed",
        world: Some(|| with_lines(conversation())),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS), Step::Point("workspace-ws-1")],
    },
    Screen {
        name: "archiving",
        spec: "sidebar/archiving.md, unconfirmed",
        // Its record says it's being archived, which its row draws whichever app asked, with the pointer away from it.
        world: Some(|| with_lines(archiving())),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "drafts",
        spec: "sidebar/rows.md, unconfirmed",
        world: Some(|| with_lines(conversation())),
        // Each workspace is shown to type in its composer, then left for the screen's workspace.
        frame: SIDEBAR,
        steps: &[
            Step::Select("alder"),
            Step::Type(DRAFT),
            Step::Select("birch"),
            Step::Type("And in Home"),
            Step::Select(FOCUS),
            Step::Point("workspace-ws-1"),
        ],
    },
];

fn with_saved_hub() -> World {
    let mut world = conversation();
    world.saved_hubs = vec!["Mac Studio"];
    world
}

fn pairing_waiting() -> World {
    let mut world = conversation();
    world.pairing = Some(PairingWorld { paired_device: None });
    world
}

fn pairing_connected() -> World {
    let mut world = conversation();
    world.pairing = Some(PairingWorld { paired_device: Some("Ada’s MacBook Air") });
    world
}

fn expiring() -> World {
    let mut world = with_lines(conversation());
    let chat = world.sessions.iter().rfind(|session| session.last_seq > Seq::default()).unwrap().id.clone();
    world.cached(&chat, 51);
    world
}
