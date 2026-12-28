use protocol::event::{Again, EventBody, FailureKind, NoticeLevel, RequestFailure, TurnOutcome};
use protocol::model::{Seq, SessionStatus};
use protocol::tail::{Retrying, Tail};
use spec_screens::chats::looked_around;
use test_hub::events::{finished_turn, text};
use test_hub::{NOW_MS, TestHub};

use super::frame::CHAT;
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::chat_world;

pub(crate) const SCREENS: &[Screen] = &[
    Screen { name: "request-failed", frame: CHAT, hub: Some(failed_world), steps: &[Step::Select(FOCUS)] },
    Screen { name: "retrying", frame: CHAT, hub: Some(retrying_world), steps: &[Step::Select(FOCUS)] },
];

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn retrying_world() -> TestHub {
    let hub = chat_world(SessionStatus::Running, looked_around());
    let chat = hub.last_session_id().unwrap();
    hub.working_for(&chat, 41_300);
    let retrying = Retrying { run: None, attempt: 3, of: Some(10), status: Some(503), delay_ms: Some(2_400) };
    hub.set_tail(&chat, Tail { retrying: Some(retrying), ..Tail::default() });
    hub
}

/// Made up with an address, as the real one's has.
pub(crate) const LIMIT_REACHED: &str = "You've reached your usage limit. Switch to another model, or manage usage at https://example.com/usage, to continue.";

/// The hub says it stopped short on the turn that failed, so its card offers to try again.
fn failed_world() -> TestHub {
    let hub = chat_world(SessionStatus::Idle, failed());
    stopped_short(&hub);
    hub
}

/// The reply has been read, as the chat in front has on a real hub.
#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
pub(super) fn stopped_short(hub: &TestHub) {
    let chat = hub.last_session_id().unwrap();
    let events = hub.events_from(&chat, Seq::default());
    let failed = events.iter().rfind(|event| matches!(event.body, EventBody::RequestFailed { .. })).unwrap().seq;
    hub.read_reply(&chat);
    hub.update_session(&chat, |s| {
        s.reply_outcome = Some(TurnOutcome::Error);
        s.retry = Some(failed);
    });
}

/// Saying it repeats the failure `again` says.
pub(super) fn refused(resets_at_ms: i64, again: Option<Again>) -> [EventBody; 2] {
    let failure = RequestFailure {
        http_status: None,
        message: LIMIT_REACHED.to_string(),
        kind: FailureKind::Limit,
        resets_at_ms: Some(resets_at_ms),
    };
    let mut ended = finished_turn(74, 0.18);
    if let EventBody::TurnEnded { outcome, result, request_failed, .. } = &mut ended {
        (*outcome, *result, *request_failed) = (TurnOutcome::Error, Some(LIMIT_REACHED.to_string()), true);
    }
    [EventBody::RequestFailed { subagent: None, failure, again, tries: Vec::new() }, ended]
}

fn failed() -> Vec<EventBody> {
    let mut events = looked_around();
    let model_set = "Set model to `opus (claude-opus-5-5)`".to_string();
    events.push(EventBody::Notice { level: NoticeLevel::Info, message: model_set, subagent: None });
    events.push(text("msg-3", "The sidebar only knows what's in `Workspace`, so I'll add the field there first."));
    events.extend(refused(NOW_MS + (4 * 24 + 6) * 60 * 60 * 1_000, None));
    events
}
