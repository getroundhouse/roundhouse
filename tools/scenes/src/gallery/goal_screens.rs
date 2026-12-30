use look::Region;
use protocol::fixtures::observed;
use protocol::model::QueuedPrompt;
use protocol::prompt::{Prompt, PromptFrom};
use spec_screens::{chats, goal_chats};
use test_hub::{TestHub, Turn};

use super::frame::{Frame, Part};
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::{chat_servers, chat_world, conversation, streaming};

const FRAME: Frame = Frame::Around(Part::Region(Region::Goal), &[Part::Region(Region::Composer)]);
const CHAT: Frame = Frame::Transcript(&[Part::Region(Region::Composer)]);
const SELECT: &[Step] = &[Step::Select(FOCUS)];
const OPEN: &[Step] = &[Step::Select(FOCUS), Step::Click("open-goal"), Step::MoveAway];

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "goal-draft",
        hub: Some(draft),
        frame: FRAME,
        steps: &[Step::Select(FOCUS), Step::Type("/goal Make the sidebar easier to read.")],
    },
    Screen { name: "goal-active", hub: Some(active), frame: FRAME, steps: SELECT },
    Screen { name: "goal-queued", hub: Some(with_queue), frame: FRAME, steps: SELECT },
    Screen { name: "goal-checklist", hub: Some(with_steps), frame: FRAME, steps: SELECT },
    Screen { name: "goal-steps", hub: Some(both), frame: FRAME, steps: SELECT },
    Screen {
        name: "goal-expanded",
        hub: Some(both),
        frame: FRAME,
        steps: &[Step::Select(FOCUS), Step::Click("steps-toggle"), Step::MoveAway],
    },
    Screen { name: "goal-detailsboth", hub: Some(both), frame: FRAME, steps: OPEN },
    Screen { name: "goal-blocked", hub: Some(blocked), frame: CHAT, steps: SELECT },
    Screen { name: "goal-before-reply", hub: Some(before_reply), frame: CHAT, steps: SELECT },
    Screen { name: "goal-before-reply-open", hub: Some(before_reply), frame: CHAT, steps: OPEN },
    Screen { name: "goal-review", hub: Some(review), frame: CHAT, steps: SELECT },
    Screen { name: "goal-history", hub: Some(history), frame: CHAT, steps: SELECT },
    Screen {
        name: "goal-history-open",
        hub: Some(history),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Click("call/event/4/0"), Step::MoveAway],
    },
    Screen { name: "goal-met", hub: Some(met), frame: CHAT, steps: SELECT },
    Screen { name: "goal-long", hub: Some(long), frame: FRAME, steps: SELECT },
];

fn draft() -> TestHub {
    let hub = conversation();
    chat_servers::on_codex(&hub);
    hub
}

fn active() -> TestHub {
    with_goal(streaming(), goal_chats::goal())
}

fn blocked() -> TestHub {
    let (events, goal) = goal_chats::blocked_goal();
    with_goal(chat_world(Turn::Idle, events), goal)
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn before_reply() -> TestHub {
    let (_, mut goal) = goal_chats::blocked_goal();
    goal.blocked_at = None;
    let hub = chat_world(Turn::Working, chats::streaming());
    hub.working_for(&hub.last_chat_id().unwrap(), 72_400);
    with_goal(hub, goal)
}

fn review() -> TestHub {
    let (events, goal) = goal_chats::goal_to_review();
    with_goal(chat_world(Turn::Idle, events), goal)
}

fn history() -> TestHub {
    let hub = chat_world(Turn::Idle, goal_chats::resolved_goal());
    chat_servers::on_codex(&hub);
    hub
}

fn met() -> TestHub {
    let (events, goal) = goal_chats::met_goal();
    with_goal(chat_world(Turn::Idle, events), goal)
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn with_goal(hub: TestHub, goal: protocol::capability::turns::Goal) -> TestHub {
    chat_servers::on_codex(&hub);
    let chat = hub.last_chat_id().unwrap();
    hub.observe(observed::goal(chat, Some(goal)));
    hub
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn with_queue() -> TestHub {
    let hub = active();
    let chat = hub.last_chat_id().unwrap();
    let queued = [
        ("queued-1", "Check the contrast of the selected workspace."),
        ("queued-2", "Find the slowest test in the desktop suite."),
    ]
    .into_iter()
    .map(|(id, text)| QueuedPrompt {
        client_msg_id: id.into(),
        revision: 0,
        prompt: Prompt::new(text),
        from: PromptFrom::Person,
        compaction: None,
    })
    .collect();
    hub.set_queue(&chat, queued, false);
    hub
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn with_steps() -> TestHub {
    let hub = active();
    let mut steps = chats::steps_active();
    steps.note = None;
    hub.say_todos(&hub.last_chat_id().unwrap(), steps);
    hub
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn both() -> TestHub {
    let hub = with_queue();
    let mut steps = chats::steps_active();
    steps.note = None;
    hub.say_todos(&hub.last_chat_id().unwrap(), steps);
    hub
}

fn long() -> TestHub {
    let mut goal = goal_chats::goal();
    goal.objective.push_str(
        "\nCheck with a branch name as long as the entire sidebar and with one short enough to fit beside the status.",
    );
    with_goal(streaming(), goal)
}
