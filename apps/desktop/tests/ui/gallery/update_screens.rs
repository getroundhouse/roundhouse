#![cfg(test)]

use desktop::updates::{Kind, Refusal};
use look::Region;
use protocol::event::EventBody;
use protocol::model::{Seq, SessionStatus};

use super::frame::{CHAT, Frame, Part, SIDEBAR, SIDEBAR_MENU, WORKSPACE_CARD};
use super::screens::FOCUS;
use super::steps::{Screen, Step, Target};
use super::worlds::{chat_world, conversation, diff, finishing_update, hub_update_found, own_hub};
use client_core::OlderSide;
use client_core::fake_hub::events::{next_seq, replied, taken, text, user_prompt};
use client_core::fake_hub::{BUILD, World};

pub(crate) const UPDATE_SCREENS: &[Screen] = &[
    Screen { name: "no-hub", spec: "updates/no-hub.md, unconfirmed", world: None, frame: Frame::Layout, steps: &[] },
    Screen { name: "hub-stopped", spec: "menus.md", world: None, frame: Frame::Layout, steps: &[Step::HubStopped] },
    Screen {
        name: "hub-stopped-strip",
        spec: "menus.md",
        world: Some(conversation),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::HubStopped],
    },
    Screen {
        name: "service-stopped",
        spec: "updates/no-hub.md, unconfirmed",
        world: None,
        frame: Frame::Layout,
        steps: &[Step::ServiceStopped],
    },
    Screen {
        name: "hub-older",
        spec: "hubs.md",
        world: None,
        frame: Frame::Layout,
        steps: &[Step::AcrossABreak(|| OlderSide::Hub { version: Some("0.9.0".to_string()) })],
    },
    Screen {
        name: "hub-older-unsaid",
        spec: "hubs.md",
        world: None,
        frame: Frame::Layout,
        steps: &[Step::AcrossABreak(|| OlderSide::Hub { version: None })],
    },
    Screen {
        name: "app-older-ready",
        spec: "hubs.md",
        world: None,
        frame: Frame::Layout,
        steps: &[Step::AcrossABreak(newer_hub), Step::UpdateReady("1.1.0")],
    },
    Screen {
        name: "app-older-checking",
        spec: "hubs.md",
        world: None,
        frame: Frame::Layout,
        steps: &[Step::AcrossABreak(newer_hub), Step::UpdateChecking],
    },
    Screen {
        name: "app-older-nothing-newer",
        spec: "hubs.md",
        world: None,
        frame: Frame::Layout,
        steps: &[Step::AcrossABreak(newer_hub), Step::UpToDate],
    },
    Screen {
        name: "app-older-not-updating",
        spec: "hubs.md",
        world: None,
        frame: Frame::Layout,
        steps: &[Step::AcrossABreak(newer_hub)],
    },
    Screen {
        name: "about",
        spec: "menus.md",
        world: Some(conversation),
        frame: Frame::Dialog,
        steps: &[Step::Select(FOCUS), Step::About, Step::WaitFor("told-ok"), Step::MoveAway],
    },
    Screen {
        name: "update-ready",
        spec: "updates/update-card.md, unconfirmed",
        world: Some(conversation),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS), Step::UpdateReady("1.0.1")],
    },
    Screen {
        name: "restart-to-update-question",
        spec: "updates/update-card.md, unconfirmed",
        world: Some(diff),
        frame: SIDEBAR,
        // The hub keeps what's typed and attached in a composer, and the gallery's hub leaves a comment being written on
        // its way, so it's the comment that restarting would lose.
        steps: &[
            Step::Select(FOCUS),
            Step::OpenFile("crates/protocol/src/model.rs"),
            Step::StartComment(99),
            Step::Type("Could this be an enum?"),
            Step::UpdateReady("1.0.1"),
            Step::Click("restart-to-update"),
        ],
    },
    Screen {
        name: "finishing-update",
        spec: "updates/update-card.md, unconfirmed",
        world: Some(finishing_update),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "update-details",
        spec: "updates/update-card.md#the-info-icon-in-the-card-s-corner-says-which-versions-the-update-is-between, unconfirmed",
        world: Some(finishing_update),
        frame: Frame::Exactly(Part::Region(Region::LeftSidebar), &[Part::Region(Region::UpdateDetails)]),
        steps: &[
            Step::Select(FOCUS),
            Step::Hover { on: Target::Id("update-details"), shows: Region::UpdateDetails.id() },
        ],
    },
    Screen {
        name: "finish-update-question",
        spec: "updates/update-card.md#restart-now-on-the-card-while-an-update-is-finishing-restarts-the-hub-at-once, unconfirmed",
        world: Some(finishing_update),
        frame: Frame::Dialog,
        steps: &[Step::Select(FOCUS), Step::AskToFinish],
    },
    Screen {
        name: "own-hub",
        spec: "updates/build-line.md#a-hub-on-another-version-that-the-app-leaves-alone-is-named-beside-the-app-s-version, unconfirmed",
        world: Some(own_hub),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "hub-update-ready",
        spec: "updates/updating-a-hub.md, unconfirmed",
        world: Some(hub_update_found),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "own-hub-card",
        spec: "updates/build-line.md#a-hub-on-another-version-that-the-app-leaves-alone-is-named-beside-the-app-s-version, unconfirmed",
        world: Some(own_hub),
        frame: BUILD_LINE_CARD,
        steps: &[Step::Select(FOCUS), Step::Hover { on: Target::Id("version"), shows: Region::BuildLineCard.id() }],
    },
    Screen {
        name: "update-problem",
        spec: "updates/build-line.md, unconfirmed",
        world: Some(conversation),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS), Step::UpdateProblem(Kind::Unreachable, "connection refused")],
    },
    Screen {
        name: "update-problem-card",
        spec: "updates/build-line.md#a-problem-updating-shows-in-place-of-the-version-until-a-later-check-works, unconfirmed",
        world: Some(conversation),
        frame: BUILD_LINE_CARD,
        steps: &[
            Step::Select(FOCUS),
            Step::UpdateProblem(
                Kind::Unreachable,
                "error sending request for url (https://updates.example.com/releases.json): connection refused",
            ),
            Step::Hover { on: Target::Id("update-problem"), shows: Region::BuildLineCard.id() },
        ],
    },
    Screen {
        name: "update-refused",
        spec: "updates/build-line.md#a-problem-updating-shows-in-place-of-the-version-until-a-later-check-works, unconfirmed",
        world: Some(conversation),
        frame: SIDEBAR,
        steps: &[
            Step::Select(FOCUS),
            Step::UpdateProblem(Kind::Refused(Refusal::Unsigned), "the update feed's signature doesn't match it"),
        ],
    },
    Screen {
        name: "update-translocated",
        spec: "updates/build-line.md#an-app-that-can-t-replace-itself-where-it-s-installed-says-so-as-it-opens, unconfirmed",
        world: Some(conversation),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS), Step::UpdateProblem(Kind::Translocated, "opened where it was downloaded")],
    },
    Screen {
        name: "checking-for-updates",
        spec: "updates/build-line.md, unconfirmed",
        world: Some(conversation),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS), Step::UpdateChecking],
    },
    Screen {
        name: "up-to-date",
        spec: "updates/build-line.md#check-for-updates-checks-for-a-newer-version-at-once, unconfirmed",
        world: Some(conversation),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS), Step::UpToDate],
    },
    Screen {
        name: "help-menu",
        spec: "updates/build-line.md, unconfirmed",
        world: Some(conversation),
        frame: SIDEBAR_MENU,
        steps: &[Step::Select(FOCUS), Step::Click("help")],
    },
    Screen {
        name: "updated",
        spec: "updates/new-version.md, unconfirmed",
        world: Some(updated),
        frame: CHAT,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "workspace-card",
        spec: "workspaces.md",
        world: Some(under_a_home_folder),
        frame: WORKSPACE_CARD,
        steps: &[Step::Select(FOCUS), Step::Hover { on: Target::Id(TITLE), shows: Region::WorkspaceCard.id() }],
    },
    Screen {
        name: "workspace-card-moving",
        spec: "updates/new-version.md, unconfirmed",
        world: Some(on_the_older_build),
        frame: WORKSPACE_CARD,
        steps: &[Step::Select(FOCUS), Step::Hover { on: Target::Id(TITLE), shows: Region::WorkspaceCard.id() }],
    },
];

const BUILD_LINE_CARD: Frame = Frame::Around(Part::Region(Region::LeftSidebar), &[Part::Region(Region::BuildLineCard)]);

fn newer_hub() -> OlderSide {
    OlderSide::Client { hub_version: "1.1.0".to_string() }
}

const TITLE: &str = "workspace-title";

/// The workspace showing is under a home folder, as a workspace is outside the gallery, with a path too long for the
/// card.
fn under_a_home_folder() -> World {
    let mut world = conversation();
    let shown = world.workspaces.iter_mut().find(|workspace| workspace.name == FOCUS).unwrap();
    shown.path = Some(format!("/Users/sam/Developer/roundhouse/workspaces/signals/{FOCUS}"));
    world
}

fn on_the_older_build() -> World {
    let mut world = under_a_home_folder();
    let workspace_id = world.workspaces.iter().find(|workspace| workspace.name == FOCUS).unwrap().id.clone();
    world.observe(protocol::fixtures::observed::worker_build(workspace_id, Some("0.9.0")));
    world
}

fn updated() -> World {
    let started = |pid, resumed, build: &str, previous_build: Option<&str>| EventBody::AgentStarted {
        pid,
        resumed,
        build: Some(build.to_string()),
        previous_build: previous_build.map(str::to_string),
        capabilities: None,
    };
    let answer = "Yes. Each workspace's row has a badge for its pull request, from the workspace's record.";
    let reply = "Yes. The badge reads the state from the workspace's record, so it's right as soon as the feed says.";
    // The hub starts the agent between each prompt and the agent taking it.
    let mut events = vec![
        user_prompt("Does the sidebar show each workspace's pull request?"),
        started(4100, false, "0.9.0", None),
        taken(Seq::new(1)),
        text("msg-1", answer),
        replied(answer, 14, 0.09),
    ];
    let asked = next_seq(&events);
    events.extend([
        user_prompt("Does the badge update when the PR merges?"),
        started(4242, true, BUILD, Some("0.9.0")),
        taken(asked),
        text("msg-2", reply),
        replied(reply, 9, 0.12),
    ]);
    chat_world(SessionStatus::Idle, events)
}
