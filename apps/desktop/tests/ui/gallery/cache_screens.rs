//! The gallery takes these after the compaction screens.

#![cfg(test)]

use look::Region;
use protocol::event::EventBody;
use protocol::model::{Seq, SessionId, SessionStatus};

use super::frame::{CHAT, Frame, Part, TURN_CARD};
use super::screens::FOCUS;
use super::steps::{Screen, Step, Target};
use super::worlds::{chat_world, conversation, titled, with_lines};
use client_core::fake_hub::World;
use client_core::fake_hub::events::{replied, text, turn_ending_with, user_prompt};
use spec_screens::chats::{self, finished};

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "turn-card-cache",
        spec: "chats.md",
        world: Some(|| cached(conversation(), 18)),
        frame: TURN_CARD,
        steps: &[
            Step::Select(FOCUS),
            Step::Hover { on: Target::Id(chats::FINISHED_TURN_END), shows: Region::TurnCard.id() },
        ],
    },
    Screen {
        name: "turn-card-cache-expired",
        spec: "chats.md",
        world: Some(|| cached(conversation(), 72)),
        frame: TURN_CARD,
        steps: &[
            Step::Select(FOCUS),
            Step::Hover { on: Target::Id(chats::FINISHED_TURN_END), shows: Region::TurnCard.id() },
        ],
    },
    Screen {
        name: "cache-expiring",
        spec: "chats.md",
        world: Some(|| cached(conversation(), 51)),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "cache-expired",
        spec: "chats.md",
        world: Some(|| cached(conversation(), 72)),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "cache-expired-rule",
        spec: "chats.md",
        world: Some(came_back),
        frame: CHAT,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "home-cache",
        spec: "home.md#a-row-shows-where-its-workspace-stands-as-its-row-in-the-sidebar-does, unconfirmed",
        world: Some(|| cached(with_lines(titled()), 51)),
        frame: Frame::Exactly(Part::Region(Region::Home), &[]),
        steps: &[Step::Select(FOCUS), Step::Click("home")],
    },
];

fn cached(mut world: World, minutes_before_now: i64) -> World {
    world.cached(&shown_chat(&world), minutes_before_now);
    world
}

fn shown_chat(world: &World) -> SessionId {
    world.sessions.iter().rfind(|session| session.last_seq > Seq::default()).unwrap().id.clone()
}

const IDLE_MS: i64 = 80 * 60_000;

fn came_back() -> World {
    let mut events = finished();
    let reply = "Yes. The badge reads the state from the workspace's record, so it's right as soon as the feed says.";
    let expired =
        EventBody::CacheExpired { idle_ms: IDLE_MS.unsigned_abs(), read_tokens: 14_755, written_tokens: 298_745 };
    let prompt = turn_ending_with(
        &mut events,
        user_prompt("Does the badge update when the PR merges?"),
        [expired, text("msg-4", reply)],
        replied(reply, 9, 0.62),
    );
    let mut world = chat_world(SessionStatus::Idle, events);
    world.idle_before(&shown_chat(&world), prompt, IDLE_MS);
    world
}
