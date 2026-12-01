#![cfg(test)]

use protocol::capability::output::{CoverLine, CoverWait};
use protocol::event::EventBody;
use protocol::model::{
    ClientDevice, Ending, Interaction, ReplyHeard, ReplyPlace, Rev, SessionId, SessionStatus, SettledBy, SpokenThrough,
};
use protocol::prompt::{Prompt, PromptFrom};
use protocol::tail::{Covering, Tail};

use desktop::workspace_pane::{CONVERSATION_MODE, CONVERSATION_TURN_ON, DICTATION_PROGRESS};

use super::capture::THIS_MAC;
use super::frame::{CHAT, CONVERSATION_BAR, CONVERSATION_CARD};
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::{conversation, sidebar};
use client_core::fake_hub::World;
use client_core::fake_hub::events::{replied, start_turn, text, turn_ending_with, user_prompt};

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "conversation-heard",
        spec: "chats.md",
        world: Some(talked_over_and_speaking),
        frame: CHAT,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "conversation-not-read-out",
        spec: "chats.md",
        world: Some(stopped_and_not_read_out),
        frame: CHAT,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "conversation-card",
        spec: "chats.md",
        world: Some(conversation),
        frame: CONVERSATION_CARD,
        steps: &[
            Step::Select(FOCUS),
            Step::Click(CONVERSATION_MODE),
            Step::WaitFor(CONVERSATION_TURN_ON),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "conversation-card-getting-ready",
        spec: "chats.md",
        world: Some(conversation),
        frame: CONVERSATION_CARD,
        steps: &[
            Step::Select(FOCUS),
            Step::StallDictationDownload,
            Step::Click(CONVERSATION_MODE),
            Step::Click(CONVERSATION_TURN_ON),
            Step::WaitFor(DICTATION_PROGRESS),
            Step::MoveAway,
        ],
    },
    Screen {
        name: "conversation-bar",
        spec: "chats.md",
        world: Some(|| waiting(this_mac())),
        frame: CONVERSATION_BAR,
        steps: &[Step::ConversationReady, Step::Select(FOCUS)],
    },
    Screen {
        name: "conversation-bar-working",
        spec: "chats.md",
        world: Some(|| working(this_mac(), false)),
        frame: CONVERSATION_BAR,
        steps: &[Step::ConversationReady, Step::Select(FOCUS)],
    },
    Screen {
        name: "conversation-bar-turn-on",
        spec: "chats.md",
        world: Some(|| waiting(this_mac())),
        frame: CONVERSATION_BAR,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "conversation-bar-getting-ready",
        spec: "chats.md",
        world: Some(|| waiting(this_mac())),
        frame: CONVERSATION_BAR,
        steps: &[Step::ConversationReady, Step::StallVoiceDownload, Step::Select(FOCUS)],
    },
    Screen {
        name: "conversation-bar-not-ready",
        spec: "chats.md",
        world: Some(|| waiting(this_mac())),
        frame: CONVERSATION_BAR,
        steps: &[Step::ConversationReady, Step::FailVoiceDownload, Step::Select(FOCUS)],
    },
    Screen {
        name: "conversation-bar-elsewhere",
        spec: "chats.md",
        world: Some(|| waiting(mac_studio())),
        frame: CONVERSATION_BAR,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "conversation-bar-elsewhere-working",
        spec: "chats.md",
        world: Some(|| working(mac_studio(), false)),
        frame: CONVERSATION_BAR,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "conversation-bar-elsewhere-speaking",
        spec: "chats.md",
        world: Some(|| working(mac_studio(), true)),
        frame: CONVERSATION_BAR,
        steps: &[Step::Select(FOCUS)],
    },
];

fn this_mac() -> ClientDevice {
    ClientDevice { id: THIS_MAC.into(), name: "Ada’s MacBook Air".into() }
}

fn mac_studio() -> ClientDevice {
    ClientDevice { id: "mac-studio".into(), name: "Mac Studio".into() }
}

const COVER_LINE: &str = "Hold on, I'm writing the brief for the parser agent, one sec.";
const ANSWER: &str = "Sure, the parser agent's on it.";

fn waiting(device: ClientDevice) -> World {
    let mut world = World::default();
    let focus = sidebar(&mut world);
    let mut events = vec![turned_on_on(device.clone())];
    let asked = said_out_loud("Can you get a subagent on the parser bug?");
    turn_ending_with(&mut events, asked, [text("msg-1", ANSWER)], replied(ANSWER, 6, 0.02));
    let chat = world.chat(&focus, SessionStatus::Idle, events);
    on(&mut world, &chat, device);
    world
}

fn working(device: ClientDevice, speaking: bool) -> World {
    let mut world = World::default();
    let focus = sidebar(&mut world);
    let mut events = vec![turned_on_on(device.clone())];
    start_turn(&mut events, said_out_loud("Can you get a subagent on the parser bug?"));
    if speaking {
        events.push(text("msg-1", ANSWER));
    }
    let chat = world.chat(&focus, SessionStatus::Running, events);
    world.working_for(&chat, 4_000);
    on(&mut world, &chat, device);
    let tail = if speaking {
        let through = ReplyPlace { block: 0, through: u32::try_from(ANSWER.find("on it").unwrap()).unwrap() };
        Tail { speaking: Some(SpokenThrough { message: "msg-1".into(), through }), ..Tail::default() }
    } else {
        let line = CoverLine { wait: CoverWait(1), number: 1, text: COVER_LINE.into() };
        Tail { covering: Some(Box::new(Covering { run: None, line })), ..Tail::default() }
    };
    world.tails.insert(chat, tail);
    world
}

fn on(world: &mut World, chat: &SessionId, device: ClientDevice) {
    let session = world.sessions.iter_mut().find(|session| &session.id == chat).unwrap();
    session.interaction = Interaction::Conversation { device: Box::new(device) };
}

const TALKED_OVER: &str = "Sure, the parser agent's on it. For the sidebar, I'd keep the badge and let the name shrink \
                           first, then hide the badge only when the name's down to a few letters.";
const SPEAKING: &str =
    "Below about two hundred pixels, I'd drop the badge and show just the mark. The name stays readable that way.";
const STOPPED: &str = "I'd call it the mark, since the sidebar already draws one for each workspace. The badge's \
                       count would move to the mark's tooltip, and the row keeps its room for the name.";
const NOT_READ_OUT: &str = "At narrow widths the row already drops the badge, so nothing changes there.";
/// Written rather than said, with Markdown, which a reply said out loud has none of.
const WRITTEN: &str = "Done. Below 200px the row draws `look::chat_mark` where the badge was:\n\n\
                       - The badge's count moves to the mark's tooltip.\n\
                       - `sidebar/row.rs` chooses between them by the row's width.";

fn talked_over_and_speaking() -> World {
    let mut world = World::default();
    let focus = sidebar(&mut world);
    let mut events = vec![turned_on()];
    let asked = said_out_loud("Can you get a subagent on the parser bug while we sort out the sidebar?");
    turn_ending_with(&mut events, asked, [text("msg-1", TALKED_OVER)], replied(TALKED_OVER, 9, 0.04));
    let asked = said_out_loud("Wait, what about narrow windows? Does the badge still fit?");
    turn_ending_with(&mut events, asked, [text("msg-2", SPEAKING)], replied(SPEAKING, 5, 0.02));
    let chat = world.chat(&focus, SessionStatus::Idle, events);
    let talked_over = Ending::TalkedOver { through: through(TALKED_OVER, "then") };
    world.replies_heard.insert(chat.clone(), vec![heard(&chat, "msg-1", talked_over)]);
    let speaking = SpokenThrough { message: "msg-2".into(), through: through(SPEAKING, "show") };
    world.tails.insert(chat, Tail { speaking: Some(speaking), ..Tail::default() });
    world
}

fn stopped_and_not_read_out() -> World {
    let mut world = World::default();
    let focus = sidebar(&mut world);
    let mut events = vec![turned_on()];
    let asked = said_out_loud("What should we call the badge once it's smaller?");
    turn_ending_with(&mut events, asked, [text("msg-1", STOPPED)], replied(STOPPED, 12, 0.03));
    let asked = said_out_loud("And in narrow windows?");
    turn_ending_with(&mut events, asked, [text("msg-2", NOT_READ_OUT)], replied(NOT_READ_OUT, 4, 0.01));
    let asked = user_prompt("Do that. Use the mark the sidebar already draws, not a new icon.");
    turn_ending_with(&mut events, asked, [text("msg-3", WRITTEN)], replied(WRITTEN, 41, 0.11));
    let chat = world.chat(&focus, SessionStatus::Idle, events);
    let stopped = Ending::Stopped { through: through(STOPPED, "count") };
    let heard = vec![heard(&chat, "msg-1", stopped), heard(&chat, "msg-2", Ending::NotReadOut)];
    world.replies_heard.insert(chat, heard);
    world
}

fn turned_on() -> EventBody {
    turned_on_on(mac_studio())
}

fn turned_on_on(device: ClientDevice) -> EventBody {
    EventBody::ConversationStarted { device }
}

fn said_out_loud(text: &str) -> EventBody {
    EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new(text).said_out_loud(), from: PromptFrom::Person }
}

fn through(reply: &str, word: &str) -> ReplyPlace {
    ReplyPlace { block: 0, through: u32::try_from(reply.find(word).unwrap()).unwrap() }
}

fn heard(chat: &SessionId, message: &str, ending: Ending) -> ReplyHeard {
    ReplyHeard {
        session_id: chat.clone(),
        message: message.into(),
        ending,
        settled_by: SettledBy::Device,
        rev: Rev::new(1),
    }
}
