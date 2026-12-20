//! The gallery takes these after the compaction screens.

use look::Region;
use protocol::event::EventBody;
use protocol::model::SessionStatus;
use spec_screens::chats::{self, finished};
use test_hub::TestHub;
use test_hub::events::{replied, text, turn_ending_with, user_prompt};

use super::frame::{CHAT, Frame, Part, TURN_CARD};
use super::screens::FOCUS;
use super::steps::{Screen, Step, Target};
use super::worlds::{chat_world, conversation, titled, with_lines};

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "turn-card-cache",
        hub: Some(|| cached(conversation(), 18)),
        frame: TURN_CARD,
        steps: &[
            Step::Select(FOCUS),
            Step::Hover { on: Target::Id(chats::FINISHED_TURN_END), shows: Region::TurnCard.id() },
        ],
    },
    Screen {
        name: "turn-card-cache-expired",
        hub: Some(|| cached(conversation(), 72)),
        frame: TURN_CARD,
        steps: &[
            Step::Select(FOCUS),
            Step::Hover { on: Target::Id(chats::FINISHED_TURN_END), shows: Region::TurnCard.id() },
        ],
    },
    Screen {
        name: "cache-expiring",
        hub: Some(|| cached(conversation(), 51)),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "cache-expired",
        hub: Some(|| cached(conversation(), 72)),
        frame: Frame::Layout,
        steps: &[Step::Select(FOCUS)],
    },
    Screen { name: "cache-expired-rule", hub: Some(came_back), frame: CHAT, steps: &[Step::Select(FOCUS)] },
    Screen {
        name: "home-cache",
        hub: Some(|| cached(with_lines(titled()), 51)),
        frame: Frame::Exactly(Part::Region(Region::Home), &[]),
        steps: &[Step::Select(FOCUS), Step::Click("home")],
    },
];

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn cached(hub: TestHub, minutes_before_now: i64) -> TestHub {
    hub.cached(&hub.last_session_id().unwrap(), minutes_before_now);
    hub
}

const IDLE_MS: i64 = 80 * 60_000;

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn came_back() -> TestHub {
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
    let hub = chat_world(SessionStatus::Idle, events);
    hub.idle_before(&hub.last_session_id().unwrap(), prompt, IDLE_MS);
    hub
}
