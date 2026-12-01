#![cfg(test)]

use protocol::event::{Again, EventBody, FailureKind, NoticeLevel, RequestFailure, TurnOutcome};
use protocol::model::SessionStatus;
use protocol::tail::{Retrying, Tail};

use super::frame::CHAT;
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::chat_world;
use client_core::fake_hub::events::{finished_turn, text};
use client_core::fake_hub::{NOW_MS, World};
use spec_screens::chats::looked_around;

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "request-failed",
        spec: "chats.md",
        frame: CHAT,
        world: Some(failed_world),
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "retrying",
        spec: "chats.md",
        frame: CHAT,
        world: Some(retrying_world),
        steps: &[Step::Select(FOCUS)],
    },
];

fn retrying_world() -> World {
    let mut world = chat_world(SessionStatus::Running, looked_around());
    let chat = world.sessions.last().unwrap().id.clone();
    let retrying = Retrying { run: None, attempt: 3, of: Some(10), status: Some(503), delay_ms: Some(2_400) };
    world.tails.insert(chat.clone(), Tail { retrying: Some(retrying), ..Tail::default() });
    world.working_for(&chat, 41_300);
    world
}

/// Made up with an address, as the real one's has.
pub(crate) const LIMIT_REACHED: &str = "You've reached your usage limit. Switch to another model, or manage usage at https://example.com/usage, to continue.";

/// The hub says it stopped short on the turn that failed, so its card offers to try again.
fn failed_world() -> World {
    let mut world = chat_world(SessionStatus::Idle, failed());
    stopped_short(&mut world);
    world
}

/// The reply has been read, as the chat in front has on a real hub: the app marks one it shows unread, and a fake hub
/// refuses to, which the window says in a banner.
pub(super) fn stopped_short(world: &mut World) {
    let chat = world.sessions.last().unwrap().id.clone();
    world.read_reply(&chat);
    world.sessions.last_mut().unwrap().reply_outcome = Some(TurnOutcome::Error);
}

/// Saying it repeats the failure `again` says.
pub(super) fn refused(resets_at_ms: i64, again: Option<Again>) -> [EventBody; 2] {
    let failure = RequestFailure {
        message: LIMIT_REACHED.to_string(),
        kind: FailureKind::Limit,
        resets_at_ms: Some(resets_at_ms),
    };
    let mut ended = finished_turn(74, 0.18);
    if let EventBody::TurnEnded { outcome, result, request_failed, .. } = &mut ended {
        (*outcome, *result, *request_failed) = (TurnOutcome::Error, Some(LIMIT_REACHED.to_string()), true);
    }
    [EventBody::RequestFailed { subagent: None, failure, again }, ended]
}

fn failed() -> Vec<EventBody> {
    let mut events = looked_around();
    let model_set = "Set model to `opus (claude-opus-5-5)`".to_string();
    events.push(EventBody::Notice { level: NoticeLevel::Info, message: model_set, subagent: None });
    events.push(text("msg-3", "The sidebar only knows what's in `Workspace`, so I'll add the field there first."));
    events.extend(refused(NOW_MS + (4 * 24 + 6) * 60 * 60 * 1_000, None));
    events
}
