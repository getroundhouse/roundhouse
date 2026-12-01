#![cfg(test)]

use protocol::event::{EventBody, TurnOutcome};
use protocol::model::{Seq, SessionStatus};

use super::frame::{CHAT, Frame, QUEUE, TABS};
use super::screens::FOCUS;
use super::steps::{Screen, Step, Target};
use super::worlds::{chat_world, conversation, queued};
use client_core::fake_hub::World;
use client_core::fake_hub::events::{command, printed, text, turn_ending_with, user_prompt};
use spec_screens::chats;

const UNTITLED_TAB: &str = "chat-chat-7";

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "turn-endings",
        spec: "chats.md",
        world: Some(|| chat_world(SessionStatus::Idle, endings())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "prompt-dropped",
        spec: "chats.md",
        world: Some(|| chat_world(SessionStatus::Idle, dropped())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "queued-changing",
        spec: "chats.md",
        world: Some(queued),
        frame: QUEUE,
        steps: &[
            Step::Select(FOCUS),
            // The first, which carries a file, which stays beside what's changed.
            Step::Hover { on: Target::Id("queued-queued-1"), shows: "edit-queued-queued-1" },
            Step::Click("edit-queued-queued-1"),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "untitled-chat",
        spec: "chats.md",
        world: Some(untitled),
        frame: TABS,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "rename-untitled-chat",
        spec: "chats.md",
        world: Some(untitled),
        frame: Frame::Dialog,
        steps: &[Step::Select(FOCUS), Step::RightClick(UNTITLED_TAB), Step::ClickItem("Rename…")],
    },
];

fn endings() -> Vec<EventBody> {
    let mut events = chats::answered(
        "Which colours does GitHub use for a PR's state?",
        "Green for open, purple for merged, red for closed, and grey for a draft.",
    );
    turn_ending_with(
        &mut events,
        user_prompt("Run the sidebar's tests, to see where they stand."),
        [
            text("msg-2", "I'll run the desktop app's sidebar tests first."),
            command("msg-3", "toolu-1", "cargo test -p desktop --test ui sidebar", None),
            printed("toolu-1", "test result: ok. 41 passed; 0 failed; 0 ignored"),
        ],
        ended(TurnOutcome::Cancelled, Vec::new(), 14_200),
    );
    let overloaded = "API Error: 529 the servers are overloaded, try again in a minute";
    turn_ending_with(
        &mut events,
        user_prompt("Then run the whole UI suite."),
        [],
        ended(TurnOutcome::Error, vec![overloaded.into()], 1_200),
    );
    events
}

fn dropped() -> Vec<EventBody> {
    let mut events = chats::steered();
    let steer = Seq::new(u64::try_from(events.len()).unwrap());
    events.extend([EventBody::PromptDropped { prompt: steer }, ended(TurnOutcome::Cancelled, Vec::new(), 31_600)]);
    events
}

fn untitled() -> World {
    let mut world = conversation();
    let focus = world.workspaces.iter().find(|workspace| workspace.name == FOCUS).unwrap().id.clone();
    world.chat(&focus, SessionStatus::Idle, Vec::new());
    world
}

fn ended(outcome: TurnOutcome, errors: Vec<String>, took_ms: u64) -> EventBody {
    EventBody::TurnEnded {
        outcome,
        result: None,
        errors,
        duration_ms: Some(took_ms),
        cost_usd: None,
        num_turns: None,
        started_at_ms: None,
        models: Vec::new(),
        tokens: None,
        only_compacted: false,
        request_failed: false,
    }
}
