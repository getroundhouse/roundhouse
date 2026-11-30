//! Watches `brain/<sessionId>/.system_generated/logs/transcript.jsonl` to settle between-turn idle wakeups.
//!
//! Workaround (`docs/standards/reviews.md`): `agy` streams between-turn updates, permission requests and elicitations
//! asynchronously over ACP while idle, but emits no ACP turn-end notification for an idle wakeup. This module tails
//! `transcript.jsonl` to notice `PLANNER_RESPONSE DONE` (with no tool calls) or `ERROR_MESSAGE` and settle the idle
//! `OwnTurn`. Remove once `agy` emits ACP turn-end notifications for idle wakeups.

use std::io::SeekFrom;
use std::path::Path;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

use protocol::event::TurnOutcome;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio::time::MissedTickBehavior;

use super::running::Shared;
use super::state::Ending;
use super::turn;

const POLL_INTERVAL: Duration = Duration::from_millis(150);
/// How long to wait for stdout streaming chunks to catch up with `PLANNER_RESPONSE DONE` in `transcript.jsonl`.
const IDLE_SETTLE_GRACE: Duration = Duration::from_millis(450);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum IdleOwnTurn {
    None,
    Active,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FinishedWakeup {
    outcome: TurnOutcome,
    expected_text: Option<String>,
    since: Instant,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Idle,
    Waking,
    Finished(FinishedWakeup),
}

#[derive(Default)]
struct TranscriptWatch {
    offset: u64,
    phase: Phase,
}

impl TranscriptWatch {
    fn new(offset: u64) -> Self {
        Self { offset, phase: Phase::Idle }
    }

    fn note_active_idle(&mut self) {
        if self.phase == Phase::Idle {
            self.phase = Phase::Waking;
        }
    }

    fn feed_bytes(&mut self, bytes: &[u8], now: Instant) {
        let Some(end) = bytes.iter().rposition(|&b| b == b'\n').map(|idx| idx + 1) else {
            return;
        };
        self.offset = self.offset.saturating_add(u64::try_from(end).unwrap_or(u64::MAX));
        for line in bytes[..end].split(|&b| b == b'\n').filter(|line| !line.is_empty()) {
            if let Ok(step) = serde_json::from_slice::<Value>(line) {
                self.on_step(&step, now);
            }
        }
    }

    fn on_step(&mut self, step: &Value, now: Instant) {
        let source = step.get("source").and_then(Value::as_str).unwrap_or_default();
        let kind = step.get("type").and_then(Value::as_str).unwrap_or_default();
        let status = step.get("status").and_then(Value::as_str).unwrap_or_default();
        if kind == "USER_INPUT" {
            self.phase = Phase::Idle;
            return;
        }
        if source == "SYSTEM" && kind == "SYSTEM_MESSAGE" {
            self.phase = Phase::Waking;
            return;
        }
        if self.phase == Phase::Idle {
            return;
        }
        match kind {
            "ERROR_MESSAGE" => {
                self.phase =
                    Phase::Finished(FinishedWakeup { outcome: TurnOutcome::Error, expected_text: None, since: now });
            }
            "PLANNER_RESPONSE" if status == "DONE" && !has_tool_calls(step) => {
                let expected_text = step
                    .get("content")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
                self.phase =
                    Phase::Finished(FinishedWakeup { outcome: TurnOutcome::Success, expected_text, since: now });
            }
            "PLANNER_RESPONSE" if status == "DONE" => {
                self.phase = Phase::Waking;
            }
            _ => {}
        }
    }

    fn finished(&self) -> Option<&FinishedWakeup> {
        match &self.phase {
            Phase::Finished(info) => Some(info),
            Phase::Idle | Phase::Waking => None,
        }
    }

    fn mark_idle(&mut self) {
        self.phase = Phase::Idle;
    }
}

fn has_tool_calls(step: &Value) -> bool {
    step.get("tool_calls").and_then(Value::as_array).is_some_and(|calls| !calls.is_empty())
}

pub(super) async fn watch(shared: Arc<Shared>, child_gone: Arc<AtomicBool>) {
    let mut interval = tokio::time::interval(POLL_INTERVAL);
    interval.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut tracker: Option<(std::path::PathBuf, TranscriptWatch)> = None;
    while !shared.run.is_gone() && !child_gone.load(Ordering::SeqCst) {
        interval.tick().await;
        let (transcript, paused, active_idle) = {
            let state = shared.state.lock();
            (
                state.transcript.clone(),
                !state.prompts.is_empty() || state.ending != Ending::Not,
                state.idle_own_turn == IdleOwnTurn::Active,
            )
        };
        let Some(cursor) = transcript else { continue };
        let path = cursor.path;
        let floor_offset = cursor.wakeup_floor;
        let (watched_path, watch_state) =
            tracker.get_or_insert_with(|| (path.clone(), TranscriptWatch::new(floor_offset)));
        if *watched_path != path {
            watched_path.clone_from(&path);
            *watch_state = TranscriptWatch::new(floor_offset);
        } else if watch_state.offset < floor_offset {
            *watch_state = TranscriptWatch::new(floor_offset);
        }
        if paused {
            continue;
        }
        if active_idle {
            watch_state.note_active_idle();
        }
        if let Some(bytes) = read_since(&path, watch_state.offset).await {
            watch_state.feed_bytes(&bytes, Instant::now());
        }
        let now = Instant::now();
        if let Some(info) = watch_state.finished().cloned()
            && should_settle_idle(&shared, &info, now)
            && turn::settle_idle_wakeup(&shared, info.outcome, watch_state.offset).await
        {
            watch_state.mark_idle();
        }
    }
}

fn should_settle_idle(shared: &Shared, info: &FinishedWakeup, now: Instant) -> bool {
    let state = shared.state.lock();
    if !state.waiting.is_empty() || !state.prompts.is_empty() || state.ending != Ending::Not {
        return false;
    }
    let buffered = state.streaming_text.as_ref().map(|(_, text)| text.as_str());
    let stream_ready = state.idle_own_turn == IdleOwnTurn::Active
        && text_ready(info.expected_text.as_deref(), buffered, state.reply.as_deref());
    stream_ready || now.duration_since(info.since) >= IDLE_SETTLE_GRACE
}

fn text_ready(expected: Option<&str>, streaming: Option<&str>, reply: Option<&str>) -> bool {
    let Some(expected) = expected else { return true };
    let matches = |text: &str| {
        let trimmed = text.trim();
        trimmed == expected || trimmed.ends_with(expected)
    };
    streaming.is_some_and(matches) || reply.is_some_and(matches)
}

async fn read_since(path: &Path, offset: u64) -> Option<Vec<u8>> {
    let len = tokio::fs::metadata(path).await.ok()?.len();
    if len <= offset {
        return None;
    }
    let mut file = tokio::fs::File::open(path).await.ok()?;
    file.seek(SeekFrom::Start(offset)).await.ok()?;
    let mut buf = Vec::new();
    file.read_to_end(&mut buf).await.ok()?;
    (!buf.is_empty()).then_some(buf)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn line(source: &str, kind: &str, status: &str, tools: &[&str]) -> Vec<u8> {
        let calls: Vec<Value> = tools.iter().map(|name| json!({ "name": name })).collect();
        let mut s = json!({ "source": source, "type": kind, "status": status, "tool_calls": calls }).to_string();
        s.push('\n');
        s.into_bytes()
    }

    #[test]
    fn wakeup_watch_ignores_user_turns_and_settles_on_final_planner_response_or_error() {
        let t0 = Instant::now();
        let mut watch = TranscriptWatch::new(0);
        watch.feed_bytes(&line("USER_EXPLICIT", "USER_INPUT", "DONE", &[]), t0);
        watch.feed_bytes(&line("MODEL", "PLANNER_RESPONSE", "DONE", &[]), t0);
        assert_eq!(watch.finished(), None, "ordinary user turn must not settle an idle wakeup");

        let partial = b"{\"source\":\"SYSTEM\",\"type\":\"SYSTEM_MESSAGE\",\"status\":\"DONE\"}";
        watch.feed_bytes(partial, t0);
        assert_eq!(watch.finished(), None, "incomplete line without newline is held back");

        let mut complete = partial.to_vec();
        complete.push(b'\n');
        complete.extend_from_slice(&line("MODEL", "PLANNER_RESPONSE", "DONE", &["run_command"]));
        watch.feed_bytes(&complete, t0);
        assert_eq!(watch.finished(), None, "tool-calling step keeps wakeup open");

        watch.feed_bytes(&line("MODEL", "PLANNER_RESPONSE", "DONE", &[]), t0);
        assert_eq!(
            watch.finished(),
            Some(&FinishedWakeup { outcome: TurnOutcome::Success, expected_text: None, since: t0 })
        );
        watch.mark_idle();

        watch.note_active_idle();
        let with_text = format!(
            "{}\n",
            json!({"source": "MODEL", "type": "PLANNER_RESPONSE", "status": "DONE", "tool_calls": [], "content": "Done [#1](https://github.com/o/r/issues/1)."})
        );
        watch.feed_bytes(with_text.as_bytes(), t0);
        assert_eq!(
            watch.finished(),
            Some(&FinishedWakeup {
                outcome: TurnOutcome::Success,
                expected_text: Some("Done [#1](https://github.com/o/r/issues/1).".into()),
                since: t0,
            }),
            "active idle wakeup settles even if SYSTEM_MESSAGE landed before wakeup_floor"
        );
        watch.mark_idle();

        watch.feed_bytes(&line("SYSTEM", "SYSTEM_MESSAGE", "DONE", &[]), t0);
        watch.feed_bytes(&line("SYSTEM", "ERROR_MESSAGE", "DONE", &[]), t0);
        assert_eq!(
            watch.finished(),
            Some(&FinishedWakeup { outcome: TurnOutcome::Error, expected_text: None, since: t0 })
        );
    }

    #[test]
    fn idle_wakeup_waits_for_full_expected_text_rather_than_first_chunk() {
        let expected = Some("Chunk 1. Chunk 2.");
        assert!(!text_ready(expected, Some("\n\nChunk 1. "), None), "first chunk alone is not ready");
        assert!(text_ready(expected, Some("\n\nChunk 1. Chunk 2."), None), "full streamed text is ready");
        assert!(text_ready(expected, None, Some("Chunk 1. Chunk 2.")), "already flushed reply is ready");
        assert!(text_ready(None, None, None), "no expected text is ready immediately");
    }
}
