use client_core::OlderSide;
use desktop::updates::{Download, Kind, Refusal};
use gpui_kit::px;
use look::Region;
use protocol::client::ClientRequest;
use protocol::event::EventBody;
use protocol::model::{Seq, SessionStatus};
use test_hub::events::{next_seq, replied, taken, text, user_prompt};
use test_hub::{BUILD, TestHub};

use super::frame::{CHAT, Frame, Part, SIDEBAR, SIDEBAR_MENU};
use super::screens::FOCUS;
use super::steps::{Screen, Step, Target};
use super::worlds::{chat_world, conversation, diff, finishing_update, hub_update_found, own_hub};

pub(crate) const UPDATE_SCREENS: &[Screen] = &[
    Screen { name: "no-hub", hub: None, frame: Frame::Layout, steps: &[] },
    Screen { name: "hub-stopped", hub: None, frame: Frame::Layout, steps: &[Step::HubStopped] },
    Screen {
        name: "hub-stopped-workspace",
        hub: Some(conversation),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS), Step::HubStopped],
    },
    Screen {
        name: "hub-stopped-menu",
        hub: Some(conversation),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("toggle-sidebar"),
            Step::HubStopped,
            Step::Click("compact-hub"),
            Step::Point("workspace-title"),
        ],
    },
    Screen { name: "service-stopped", hub: None, frame: Frame::Layout, steps: &[Step::ServiceStopped] },
    Screen {
        name: "no-key",
        hub: None,
        frame: Frame::Layout,
        steps: &[Step::NoKey("the Keychain is locked or refused the app: User canceled the operation.")],
    },
    Screen {
        name: "hub-older",
        hub: None,
        frame: Frame::Layout,
        steps: &[Step::AcrossABreak(|| OlderSide::Hub { version: Some("0.9.0".to_string()) })],
    },
    Screen {
        name: "hub-older-unsaid",
        hub: None,
        frame: Frame::Layout,
        steps: &[Step::AcrossABreak(|| OlderSide::Hub { version: None })],
    },
    Screen {
        name: "app-older-ready",
        hub: None,
        frame: Frame::Layout,
        steps: &[Step::AcrossABreak(newer_hub), Step::UpdateReady("1.1.0")],
    },
    Screen {
        name: "app-older-checking",
        hub: None,
        frame: Frame::Layout,
        steps: &[Step::AcrossABreak(newer_hub), Step::UpdateChecking],
    },
    Screen {
        name: "app-older-nothing-newer",
        hub: None,
        frame: Frame::Layout,
        steps: &[Step::AcrossABreak(newer_hub), Step::UpToDate],
    },
    Screen { name: "app-older-not-updating", hub: None, frame: Frame::Layout, steps: &[Step::AcrossABreak(newer_hub)] },
    Screen {
        name: "about",
        hub: Some(conversation),
        frame: Frame::Dialog,
        steps: &[Step::Select(FOCUS), Step::About, Step::WaitFor("told-ok"), Step::MoveAway],
    },
    Screen {
        name: "update-download-start",
        hub: Some(conversation),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS), Step::UpdateDownload(Download::Percent(0))],
    },
    Screen {
        name: "downloading-update",
        hub: Some(conversation),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS), Step::UpdateDownload(Download::Percent(64))],
    },
    Screen {
        name: "update-download-narrow",
        hub: Some(conversation),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS), Step::LeftSidebarWidth(px(220.0)), Step::UpdateDownload(Download::Percent(100))],
    },
    Screen {
        name: "update-download-wide",
        hub: Some(conversation),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS), Step::LeftSidebarWidth(px(480.0)), Step::UpdateDownload(Download::Percent(64))],
    },
    Screen {
        name: "update-download-unknown",
        hub: Some(conversation),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS), Step::UpdateDownload(Download::UnknownSize)],
    },
    Screen {
        name: "verifying-update",
        hub: Some(conversation),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS), Step::UpdateDownload(Download::Verifying)],
    },
    Screen {
        name: "update-ready",
        hub: Some(conversation),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS), Step::UpdateReady("1.0.1")],
    },
    Screen {
        name: "restart-to-update-question",
        hub: Some(comment_on_its_way),
        frame: SIDEBAR,
        // The hub keeps what's typed and attached in a composer, and this hub leaves a comment being written on its
        // way, so it's the comment that restarting would lose.
        steps: &[
            Step::Select(FOCUS),
            Step::OpenFile("crates/protocol/src/model.rs"),
            Step::StartComment(99),
            Step::Type("Could this be an enum?"),
            Step::UpdateReady("1.0.1"),
            Step::Click("restart-to-update"),
            Step::WaitFor("update-question"),
        ],
    },
    Screen {
        name: "finishing-update",
        hub: Some(finishing_update),
        frame: SIDEBAR,
        steps: &[Step::ClientSeven, Step::Select(FOCUS)],
    },
    Screen {
        name: "update-details",
        hub: Some(finishing_update),
        frame: Frame::Exactly(Part::Region(Region::LeftSidebar), &[Part::Region(Region::UpdateDetails)]),
        steps: &[
            Step::ClientSeven,
            Step::Select(FOCUS),
            Step::Hover { on: Target::Id("update-details"), shows: Region::UpdateDetails.id() },
        ],
    },
    Screen {
        name: "finish-update-question",
        hub: Some(finishing_update),
        frame: Frame::Dialog,
        steps: &[Step::ClientSeven, Step::Select(FOCUS), Step::AskToFinish],
    },
    Screen { name: "own-hub", hub: Some(own_hub), frame: SIDEBAR, steps: &[Step::Select(FOCUS)] },
    Screen {
        name: "hub-update-ready",
        hub: Some(hub_update_found),
        frame: SIDEBAR,
        steps: &[Step::ClientSeven, Step::Select(FOCUS), Step::WaitFor("update-hub")],
    },
    Screen {
        name: "manual-updates",
        hub: Some(own_hub),
        frame: Frame::Layout,
        steps: &[
            Step::ClientSeven,
            Step::Select(FOCUS),
            Step::OnAPairedHub("Mac Studio"),
            Step::OpenSettings,
            Step::Click("settings-page-hub-updates"),
            Step::WaitFor("installed-version"),
        ],
    },
    Screen {
        name: "update-problem",
        hub: Some(conversation),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS), Step::UpdateProblem(Kind::Unreachable, "connection refused")],
    },
    Screen {
        name: "update-problem-card",
        hub: Some(conversation),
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
        hub: Some(conversation),
        frame: SIDEBAR,
        steps: &[
            Step::Select(FOCUS),
            Step::UpdateProblem(Kind::Refused(Refusal::Unsigned), "the update feed's signature doesn't match it"),
        ],
    },
    Screen {
        name: "update-translocated",
        hub: Some(conversation),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS), Step::UpdateProblem(Kind::Translocated, "opened where it was downloaded")],
    },
    Screen {
        name: "checking-for-updates",
        hub: Some(conversation),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS), Step::UpdateChecking],
    },
    Screen {
        name: "up-to-date",
        hub: Some(conversation),
        frame: SIDEBAR,
        steps: &[Step::Select(FOCUS), Step::UpToDate],
    },
    Screen {
        name: "checkout-note",
        hub: Some(conversation),
        frame: SIDEBAR,
        steps: &[Step::Checkout("Check the split diff with both sidebars open."), Step::Select(FOCUS)],
    },
    Screen {
        name: "help-over-update",
        hub: Some(conversation),
        frame: SIDEBAR_MENU,
        steps: &[Step::Select(FOCUS), Step::UpdateReady("1.0.1"), Step::Click("help")],
    },
    Screen {
        name: "help-menu",
        hub: Some(conversation),
        frame: SIDEBAR_MENU,
        steps: &[Step::Select(FOCUS), Step::Click("help")],
    },
    Screen { name: "updated", hub: Some(updated), frame: CHAT, steps: &[Step::Select(FOCUS)] },
];

const BUILD_LINE_CARD: Frame = Frame::Around(Part::Region(Region::LeftSidebar), &[Part::Region(Region::BuildLineCard)]);

pub(super) fn newer_hub() -> OlderSide {
    OlderSide::Client { hub_version: "1.1.0".to_string() }
}

fn comment_on_its_way() -> TestHub {
    let hub = diff();
    hub.wire().hold_forever(|req| matches!(req, ClientRequest::WorkspaceCommentDraft(_)));
    hub
}

fn updated() -> TestHub {
    let started = |pid, resumed, build: &str, previous_build: Option<&str>| EventBody::AgentStarted {
        login: None,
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
