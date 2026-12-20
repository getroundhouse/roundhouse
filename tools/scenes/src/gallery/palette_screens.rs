use gpui_kit::px;
use protocol::fixtures::events::{replied, text, turn_ending_with, user_prompt};
use protocol::model::{Local, OwnPullRequest, PrState, SessionStatus, Title, WorkspaceStatus};
use spec_screens::chats;
use test_hub::{HOUR_MS, NOW_MS, TestHub};

use super::frame::Frame;
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::titled;

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
pub(super) fn searchable() -> TestHub {
    let hub = titled();
    let cedar = hub.find_workspace("cedar").unwrap();
    let project = hub.workspace_record(&cedar).project_id;
    let question = "Where can I see the setup log if I switch to another workspace in the sidebar?";
    let answer = "Select the workspace in the sidebar and click Setup above the chat. The log stays there even after \
                  setup finishes, so you can go back and check what ran.";
    hub.chat(&cedar, SessionStatus::Idle, chats::answered(question, answer));
    let chestnut = hub.workspace(&project, "chestnut-3");
    hub.chat(
        &chestnut,
        SessionStatus::Idle,
        chats::answered(
            "Can we remember which folders I had open in the sidebar when the hub reconnects?",
            "The sidebar now restores the expanded folders for each workspace.",
        ),
    );
    let cottonwood = hub.workspace(&project, "cottonwood-2");
    let mut events = chats::answered(
        "The sidebar scrolls to the top every time a file changes. Can we keep the selected file in view?",
        "I’ll check what happens when the list reloads.",
    );
    let reply = "I kept the selection by file path and restored the scroll position after the sidebar refreshes.";
    let latest = turn_ending_with(
        &mut events,
        user_prompt("Does the selection survive a refresh now?"),
        [text("msg-2", reply)],
        replied(reply, 9, 0.04),
    );
    let chat = hub.chat(&cottonwood, SessionStatus::Idle, events);
    hub.idle_before(&chat, latest, 3 * 24 * HOUR_MS);
    let maple = hub.workspace(&project, "maple");
    let prompt = "When a PR merges, keep the row in place in the sidebar. I still want to see the last reply.";
    let reply = "I’ll change the mark to show the merge and leave the workspace where it is until you archive it.";
    hub.chat(&maple, SessionStatus::Idle, chats::answered(prompt, reply));
    hub.update_workspace(&maple, |w| w.status = WorkspaceStatus::Archived);
    workspace_rows(&hub);
    hub
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn workspace_rows(hub: &TestHub) {
    for (name, title, branch, number, minutes_ago) in [
        ("cedar", "New workspace setup logs", "cedar/setup-log-history", Some(2417), 2),
        (
            "cottonwood-2",
            "Keep the selected file in view when the sidebar reloads",
            "cottonwood-2/preserve-selection-on-sidebar-refresh",
            Some(2413),
            7,
        ),
        ("chestnut-3", "Restore sidebar folders on reconnect", "chestnut-3/start", None, 13),
        ("birch", "Speed up large diffs in the changes sidebar", "birch/lazy-diff-stats", Some(2398), 21),
        ("elm", "Retry a failed deployment from the job log", "elm/retry-failed-jobs", None, 36),
        ("maple", "Keep merged pull requests visible", "sidebar", Some(2284), 38),
        ("hazel", "Remember collapsed sidebar groups", "hazel/sidebar-groups", Some(1139), 14 * 24 * 60),
    ] {
        let id = hub.find_workspace(name).unwrap();
        let workspace = hub.update_workspace(&id, |w| {
            w.title = Title::tidied(title);
            w.branch = branch.into();
            let active = NOW_MS - minutes_ago * 60_000;
            w.user_active_at_ms = Some(active);
            if w.status == WorkspaceStatus::Archived {
                w.created_at_ms = w.created_at_ms.min(active);
                w.archived_at_ms = Some(active);
            }
        });
        if let Some(number) = number {
            let mut pull_request = protocol::fixtures::pull_request(number);
            pull_request.summary.said.about.title = title.to_string();
            if workspace.status == WorkspaceStatus::Archived {
                pull_request.summary.said.state = PrState::Merged;
            }
            hub.set_pull_request(&id, Some(&OwnPullRequest { pull_request, local: Local::default() }));
        }
    }
}

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "command-palette",
        hub: Some(searchable),
        frame: Frame::Dialog,
        steps: &[Step::Select(FOCUS), Step::Press("secondary-k")],
    },
    Screen {
        name: "palette-narrow",
        hub: Some(searchable),
        frame: Frame::Dialog,
        steps: &[Step::Select(FOCUS), Step::WindowWidth(px(640.0)), Step::Press("secondary-k")],
    },
    Screen {
        name: "palette-compact",
        hub: Some(searchable),
        frame: Frame::Dialog,
        steps: &[Step::Select(FOCUS), Step::WindowWidth(px(480.0)), Step::Press("secondary-k"), Step::Type("sidebar")],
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
            Step::ClientSeven,
            Step::Select(FOCUS),
            Step::Press("secondary-k"),
            Step::Type("sidebar"),
            Step::Press("secondary-enter"),
            Step::WaitFor("go-to-message"),
        ],
    },
    Screen {
        name: "transcript-results",
        hub: Some(searchable),
        frame: Frame::Dialog,
        steps: &[
            Step::ClientSeven,
            Step::Select(FOCUS),
            Step::WindowWidth(px(480.0)),
            Step::Press("secondary-shift-k"),
            Step::Type("sidebar"),
            Step::WaitFor("transcript-results"),
        ],
    },
    Screen {
        name: "transcript-preview",
        hub: Some(searchable),
        frame: Frame::Dialog,
        steps: &[
            Step::ClientSeven,
            Step::Select(FOCUS),
            Step::WindowWidth(px(480.0)),
            Step::Press("secondary-shift-k"),
            Step::Type("sidebar"),
            Step::WaitFor("transcript-results"),
            Step::Press("secondary-enter"),
            Step::WaitFor("go-to-message"),
        ],
    },
    Screen {
        name: "transcript-older",
        hub: Some(searchable),
        frame: Frame::Dialog,
        steps: &[
            Step::ClientSeven,
            Step::Select(FOCUS),
            Step::WindowWidth(px(640.0)),
            Step::Press("secondary-shift-k"),
            Step::Type("sidebar"),
            Step::WaitFor("transcript-results"),
            Step::Press("secondary-g"),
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
            Step::ClientSeven,
            Step::Select(FOCUS),
            Step::Press("secondary-k"),
            Step::Type("keep the row"),
            Step::Press("secondary-enter"),
            Step::WaitFor("go-to-message"),
        ],
    },
    Screen {
        name: "archived-workspace-menu",
        hub: Some(searchable),
        frame: Frame::Layout,
        steps: &[
            Step::Select(FOCUS),
            Step::Press("secondary-k"),
            Step::Type("maple"),
            Step::Press("enter"),
            Step::WaitFor("restore-workspace"),
            Step::Click("archived-workspace-more"),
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
