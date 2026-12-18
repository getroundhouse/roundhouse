use look::Region;
use protocol::capability::calls::Call;
use protocol::event::EventBody;
use protocol::fixtures::{ApprovalRequest, approval_request, plan};
use protocol::model::{SessionStatus, ToolUseId};
use spec_screens::chats;
use test_hub::TestHub;
use test_hub::events::{first_turn, printed, replied, text, typed_call, user_prompt};

use super::frame::{CHAT, CONTEXT};
use super::screens::FOCUS;
use super::steps::{Screen, Step, Target};
use super::tool_chats;
use super::worlds::{chat_world, context, in_plan_mode};

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "tool-output-alone",
        hub: Some(|| chat_world(SessionStatus::Idle, output_alone())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open("Output")],
    },
    Screen {
        name: "tool-advisor-waiting",
        hub: Some(advisor_waiting),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open("Ask the advisor")],
    },
    Screen {
        name: "plan-approval",
        hub: Some(|| in_plan_mode(chat_world(SessionStatus::WaitingApproval, planned()))),
        frame: CHAT,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "context-working",
        hub: Some(context_working),
        frame: CONTEXT,
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor("usage"),
            Step::Hover { on: Target::Id("context"), shows: Region::ContextCard.id() },
        ],
    },
];

const TEST_OUTPUT: &str = "running 42 tests
test sidebar::rows_follow_the_hub ... ok
test sidebar::badge_keeps_its_width ... FAILED
test sidebar::hidden_projects_stay_hidden ... ok

failures:
    sidebar::badge_keeps_its_width

test result: FAILED. 41 passed; 1 failed; 0 ignored";

fn output_alone() -> Vec<EventBody> {
    let reply = "One failed: `badge_keeps_its_width`. The badge is drawn after the name, which doesn't shrink, so at \
                 this width it runs over the name.";
    first_turn(
        user_prompt("Did the sidebar's tests pass in the run you started?"),
        [printed("toolu-0", TEST_OUTPUT), text("msg-1", reply), replied(reply, 6, 0.02)],
    )
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn advisor_waiting() -> TestHub {
    let events = first_turn(
        user_prompt(tool_chats::ASK),
        [
            text("msg-1", "Before I change `Aspect`, I'll ask the advisor whether the plan holds up."),
            typed_call("msg-2", "srvtoolu-1", Call::Advisor),
        ],
    );
    let hub = chat_world(SessionStatus::Running, events);
    hub.working_for(&hub.last_session_id().unwrap(), 64_200);
    hub
}

const PLAN: &str = "**Show each workspace's PR state in the sidebar**

1. Add `pull_request: Option<PullRequest>` to `Workspace`, which the hub fills in from GitHub for each branch.
2. Send it with the workspace's notice, so every client has it from the feed.
3. Draw it as a badge after the name in the sidebar's row, kept at its own width.
4. Draw each state of the badge in the gallery.";

fn planned() -> Vec<EventBody> {
    let mut events = chats::looked_around();
    for event in &mut events {
        if let EventBody::AgentInit { mode, .. } = event {
            *mode = Some(protocol::fixtures::plan_mode());
        }
    }
    events.push(text("msg-3", "That's all it needs. Here's the plan."));
    events.push(typed_call("msg-4", "toolu-3", Call::Plan));
    events.push(
        ApprovalRequest { tool_use_id: Some(ToolUseId::from("toolu-3")), ..approval_request("approval-1", plan(PLAN)) }
            .into(),
    );
    events
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn context_working() -> TestHub {
    let hub = context();
    let id = hub.last_session_id().unwrap();
    hub.update_session(&id, |s| s.status = SessionStatus::Running);
    hub.working_for(&id, 21_400);
    hub
}
