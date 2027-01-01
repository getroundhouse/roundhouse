use desktop::reading_aloud::READ_ALOUD_TURN_ON;
use gpui_kit::px;
use look::Region;
use protocol::event::{EventBody, TurnOutcome};
use protocol::model::Seq;
use spec_screens::chats;
use spec_screens::model_chats::{self, Change};
use test_hub::events::{command, printed, replied, text, turn_ending_with, user_prompt};
use test_hub::{TestHub, Turn};

use super::frame::{CHAT, Frame, Part, QUEUE, TABS, TURN_CARD};
use super::screens::FOCUS;
use super::steps::{Screen, Step, Target};
use super::worlds::{chat_world, conversation, queued, sidebar};

fn changed(change: Change) -> TestHub {
    let hub = TestHub::builder().adapters_with_static_claude(agents::offers()).build();
    let focus = sidebar(&hub);
    let chat = hub.chat(&focus, Turn::Idle, model_chats::finished(change));
    hub.set_agent(&chat, |s| {
        s.selection.agent = protocol::model::AgentKind::Codex;
        s.selection.model = change.codex_model();
    });
    hub.last_turn_took(&chat, 108_000);
    hub
}

const SHOW_MODELS: &[Step] =
    &[Step::Select(FOCUS), Step::Hover { on: Target::Id(model_chats::END), shows: Region::TurnCard.id() }];

const UNTITLED_TAB: &str = "chat-chat-7";

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "model-rerouted",
        hub: Some(|| changed(Change::AfterFirstReply)),
        frame: CHAT,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "turn-card-rerouted",
        hub: Some(|| changed(Change::AfterFirstReply)),
        frame: TURN_CARD,
        steps: SHOW_MODELS,
    },
    Screen {
        name: "turn-card-requested",
        hub: Some(|| changed(Change::BeforeFirstReply)),
        frame: TURN_CARD,
        steps: SHOW_MODELS,
    },
    Screen {
        name: "turn-card-after-plan",
        hub: Some(|| changed(Change::AfterPlan)),
        frame: TURN_CARD,
        steps: SHOW_MODELS,
    },
    Screen {
        name: "turn-endings",
        hub: Some(|| chat_world(Turn::Idle, endings())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "read-aloud-card",
        hub: Some(|| chat_world(Turn::Idle, read_aloud())),
        frame: Frame::Transcript(&[Part::Region(Region::ReadAloudCard)]),
        steps: &[Step::Select(FOCUS), Step::Click(READ_ALOUD), Step::WaitFor(READ_ALOUD_TURN_ON), Step::MoveAway],
    },
    Screen {
        name: "read-aloud-reading",
        hub: Some(|| chat_world(Turn::Idle, read_aloud())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::SpeechReadySilently, Step::Click(READ_ALOUD), Step::MoveAway],
    },
    Screen {
        name: "prompt-dropped",
        hub: Some(|| chat_world(Turn::Idle, dropped())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "queue-another-model",
        hub: Some(queued),
        frame: QUEUE,
        steps: &[
            Step::Select(FOCUS),
            Step::WindowWidth(px(480.0)),
            Step::Press("secondary-1"),
            Step::WaitFor("composer-warning"),
        ],
    },
    Screen {
        name: "queued-narrow",
        hub: Some(queued),
        frame: QUEUE,
        steps: &[
            Step::Select(FOCUS),
            Step::WindowWidth(px(480.0)),
            Step::Hover { on: Target::Id("queued-queued-2"), shows: "edit-queued-queued-2" },
        ],
    },
    Screen {
        name: "queued-changing-narrow",
        hub: Some(queued),
        frame: QUEUE,
        steps: &[
            Step::Select(FOCUS),
            Step::WindowWidth(px(480.0)),
            Step::Hover { on: Target::Id("queued-queued-1"), shows: "edit-queued-queued-1" },
            Step::Click("edit-queued-queued-1"),
            Step::WaitFor("queued-image-sketch"),
        ],
    },
    Screen {
        name: "queued-changing",
        hub: Some(queued),
        frame: QUEUE,
        steps: &[
            Step::Select(FOCUS),
            // The attached file stays above the text while the prompt is being edited.
            Step::Hover { on: Target::Id("queued-queued-1"), shows: "edit-queued-queued-1" },
            Step::Click("edit-queued-queued-1"),
            Step::WaitFor("queued-image-sketch"),
            Step::MoveAway,
        ],
    },
    Screen { name: "untitled-chat", hub: Some(untitled), frame: TABS, steps: &[Step::Select(FOCUS)] },
    Screen {
        name: "rename-untitled-chat",
        hub: Some(untitled),
        frame: Frame::Dialog,
        steps: &[Step::Select(FOCUS), Step::RightClick(UNTITLED_TAB), Step::ClickItem("Rename…")],
    },
];

/// The Read aloud of [`read_aloud`]'s second turn, whose end is its eighth event.
const READ_ALOUD: &str = "read-aloud/event/8/0";

/// A turn before the one read, so its card has room above it.
fn read_aloud() -> Vec<EventBody> {
    let mut events = chats::answered(
        "Which colours does GitHub use for a PR's state?",
        "Green for open, purple for merged, red for closed, and grey for a draft.",
    );
    let said = "Yes. A draft that's been reviewed stays grey until it's marked ready.";
    turn_ending_with(
        &mut events,
        user_prompt("Does a draft keep its colour once it's reviewed?"),
        [text("msg-2", said)],
        replied(said, 6, 0.02),
    );
    events
}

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

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn dropped() -> Vec<EventBody> {
    let mut events = chats::steered();
    let steer = Seq::new(u64::try_from(events.len()).unwrap());
    events.extend([EventBody::PromptDropped { prompt: steer }, ended(TurnOutcome::Cancelled, Vec::new(), 31_600)]);
    events
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn untitled() -> TestHub {
    let hub = conversation();
    let focus = hub.find_workspace(FOCUS).unwrap();
    hub.chat(&focus, Turn::Idle, Vec::new());
    hub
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
        reroutes: Vec::new(),
        only_compacted: false,
        request_failed: false,
        reply: None,
    }
}
