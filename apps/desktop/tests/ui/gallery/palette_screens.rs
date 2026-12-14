#![cfg(test)]

use protocol::fixtures::events::{replied, text, turn_ending_with, user_prompt};
use protocol::model::{SessionStatus, Title, WorkspaceStatus};
use test_hub::TestHub;

use super::frame::Frame;
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::titled;

fn searchable() -> TestHub {
    let hub = titled();
    let project = hub.projects().into_iter().find(|p| p.name == "roundhouse").unwrap();
    let cedar = hub.find_workspace("cedar").unwrap();
    let mut active = Vec::new();
    let question = "Should the sidebar change after a merge?";
    let answer = "Keep the sidebar in the same order until you archive a workspace.";
    turn_ending_with(&mut active, user_prompt(question), [text("answer", answer)], replied(answer, 3, 0.01));
    hub.chat(&cedar, SessionStatus::Idle, active);
    hub.update_workspace(&cedar, |w| w.title = Title::tidied("New workspace setup"));
    let id = hub.workspace(&project.id, "maple");
    let mut events = Vec::new();
    let prompt = "When a PR merges, keep the row in place in the sidebar. I still want to see the last reply.";
    let reply = "I’ll change the mark to show the merge and leave the workspace where it is until you archive it.";
    turn_ending_with(&mut events, user_prompt(prompt), [text("answer", reply)], replied(reply, 3, 0.01));
    hub.chat(&id, SessionStatus::Idle, events);
    hub.update_workspace(&id, |w| {
        w.title = Title::tidied("Keep merged PRs visible");
        w.branch = "sidebar".into();
        w.status = WorkspaceStatus::Archived;
        w.archived_at_ms = Some(w.created_at_ms);
    });
    hub
}

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "command-palette",
        hub: Some(searchable),
        frame: Frame::Dialog,
        steps: &[Step::Select(FOCUS), Step::Press("secondary-k")],
    },
    Screen {
        name: "palette-workspaces",
        hub: Some(searchable),
        frame: Frame::Dialog,
        steps: &[Step::Select(FOCUS), Step::Press("secondary-k"), Step::Type("sidebar")],
    },
    Screen {
        name: "palette-commands",
        hub: Some(searchable),
        frame: Frame::Dialog,
        steps: &[Step::Select(FOCUS), Step::Press("secondary-k"), Step::Type("> new")],
    },
    Screen {
        name: "palette-exact",
        hub: Some(searchable),
        frame: Frame::Dialog,
        steps: &[Step::Select(FOCUS), Step::Press("secondary-k"), Step::Type("new workspace")],
    },
    Screen {
        name: "palette-archive-filter",
        hub: Some(searchable),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::Press("secondary-k"),
            Step::Type("sidebar"),
            Step::Click("palette-archive"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "palette-no-workspace",
        hub: Some(searchable),
        frame: Frame::Dialog,
        steps: &[Step::Select(FOCUS), Step::Press("secondary-k"), Step::Type("keep the row")],
    },
    Screen {
        name: "transcript-groups",
        hub: Some(searchable),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::Press("secondary-k"),
            Step::Type("sidebar"),
            Step::Press("secondary-enter"),
            Step::WaitFor("go-to-message"),
        ],
    },
    Screen {
        name: "transcript-start",
        hub: Some(searchable),
        frame: Frame::Dialog,
        steps: &[Step::Select(FOCUS), Step::Click("search")],
    },
    Screen {
        name: "transcript-search",
        hub: Some(searchable),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::Press("secondary-k"),
            Step::Type("keep the row"),
            Step::Press("secondary-enter"),
            Step::WaitFor("go-to-message"),
        ],
    },
    Screen {
        name: "archived-workspace",
        hub: Some(searchable),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::Press("secondary-k"),
            Step::Type("maple"),
            Step::Press("enter"),
            Step::WaitFor("restore-workspace"),
        ],
    },
];
