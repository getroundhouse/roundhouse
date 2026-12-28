use std::time::Duration;

use client_core::prompt_cache::{cache_worth_telling, idle_cache};
use client_core::records::Snapshot;
use client_core::session_log::SessionLog;
use client_ui::LiveChip;
use gpui_kit::{Context, Task};
use protocol::model::{
    Follow, FollowOf, PromptCache, Seq, Session, SetupStatus, Subagent, SubagentId, SubagentStatus, WaitRead,
    WorkspaceStatus,
};

use super::Transcript;
use crate::task_lines::Work;

/// For its tenths.
const TICK: Duration = Duration::from_millis(100);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct AtWork {
    /// Whether the agent is working, which the transcript ends with the working line for. While the agent waits on
    /// someone, its card says so instead.
    pub(crate) working: bool,
    /// By the hub's clock. `None` until one has.
    pub(crate) turn_started_at_ms: Option<i64>,
    /// Tasks of this chat or subagent, followed by the hub's open follows. The CLI's wait tasks are copies.
    pub(crate) background: Vec<Work>,
    /// 0 until one has.
    pub(crate) reply_seq: Seq,
    /// As [`Session::retry`] says.
    pub(crate) retry: Option<Seq>,
    /// While the agent waits on the person mid-turn, the newest turn's line is an earlier turn's, and says nothing of
    /// it.
    pub(crate) cache: Option<IdleCache>,
}

/// The prompt cache while the agent is idle, as [`client_core::prompt_cache::idle_cache`] says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct IdleCache {
    pub(crate) cache: PromptCache,
    /// As [`client_core::prompt_cache::cache_worth_telling`] says.
    pub(crate) worth_telling: bool,
}

/// An open follow, and what it reads, as [`Snapshot::wait_read`] says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OpenFollow {
    pub(crate) follow: Follow,
    pub(crate) read: Option<WaitRead>,
    pub(crate) destination: Option<(LiveChip, &'static str)>,
}

impl OpenFollow {
    fn of(follow: &Follow, records: &Snapshot) -> Self {
        let destination = match &follow.of {
            FollowOf::Chat { session } => LiveChip::of_chat(records, session).map(|chip| (chip, "")),
            FollowOf::Start { workspace } => start_progress(records, workspace),
            FollowOf::PullRequests(_) | FollowOf::Unknown => None,
        };
        Self { follow: follow.clone(), read: records.wait_read(follow), destination }
    }
}

/// Setup can finish unsuccessfully and still leave a prompt to deliver.
fn start_progress(records: &Snapshot, id: &protocol::model::WorkspaceId) -> Option<(LiveChip, &'static str)> {
    let workspace = records.workspace(id)?;
    let stage = if workspace.status == WorkspaceStatus::Creating {
        "creating workspace"
    } else if workspace.setup == SetupStatus::Running {
        "setting up"
    } else if records.sessions(id).is_empty() {
        "starting chat"
    } else {
        "sending prompt"
    };
    Some((LiveChip::of_workspace(records, id)?, stage))
}

impl AtWork {
    pub(crate) fn of(records: &Snapshot, session: &Session) -> Self {
        let cache = records.conversation_cache(session);
        let mut background = part_of(None, session);
        background.extend(session.follows.iter().map(|follow| Work::Follow(OpenFollow::of(follow, records))));
        AtWork {
            working: session.status.is_working(),
            turn_started_at_ms: session.turn_started_at_ms,
            background,
            reply_seq: session.reply_seq,
            retry: session.retry,
            cache: idle_cache(session, cache).filter(|_| !session.status.in_turn()).map(|held| IdleCache {
                cache: held.clone(),
                worth_telling: cache_worth_telling(session, cache).is_some(),
            }),
        }
    }

    /// The record comes apart from the chat's prompts, so one sent since takes Retry away too, and a second press can't
    /// send it again.
    pub(super) fn retry_at(&self, log: &SessionLog) -> Option<Seq> {
        self.retry.filter(|failed| !log.has_prompts_waiting() && !log.prompted_after(*failed))
    }

    /// Ends with the working line while it is, then what's part of its work in the background.
    pub(super) fn of_subagent(subagent: &Subagent, session: Option<&Session>) -> Self {
        AtWork {
            working: subagent.status == SubagentStatus::Working,
            turn_started_at_ms: Some(subagent.started_at_ms),
            background: session.map_or_else(Vec::new, |session| part_of(Some(&subagent.id), session)),
            reply_seq: Seq::default(),
            retry: None,
            cache: None,
        }
    }
}

/// The background tasks that are part of `subagent`'s work, or of no subagent's, as the chat's tasks are.
fn part_of(subagent: Option<&SubagentId>, session: &Session) -> Vec<Work> {
    session.background_tasks.iter().filter(|task| task.part_of.as_ref() == subagent).filter_map(Work::task).collect()
}

/// Redraws what shows a time as it passes. While the agent works, that's the time so far, every [`TICK`], which keeps
/// the time going when Reduce Motion holds the mark still. Otherwise it's how long the cache has left, as each minute
/// goes.
pub(super) fn tick(at_work: &AtWork, cx: &mut Context<Transcript>) -> Option<Task<()>> {
    if at_work.working {
        return Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            }
        }));
    }
    let (cache, reply) = (at_work.cache.as_ref()?.cache.clone(), at_work.reply_seq);
    let expires_at_ms = cache.expires_at_ms()?;
    Some(cx.spawn(async move |this, cx| {
        loop {
            let Ok(now_ms) = this.update(cx, |_, cx| look::now_ms(cx)) else { return };
            let Some(wait_ms) = look::next_minute_in_ms(expires_at_ms - now_ms) else { return };
            cx.background_executor().timer(Duration::from_millis(wait_ms.unsigned_abs())).await;
            let redrawn = this.update(cx, |transcript, cx| {
                transcript.redraw_reply(reply);
                cx.notify();
            });
            if redrawn.is_err() {
                return;
            }
        }
    }))
}

#[cfg(test)]
mod tests {
    use protocol::model::Seq;

    use super::AtWork;
    use crate::fixtures::{event, failed_request, log, prompt, turn_ended};

    #[test]
    fn retry_goes_as_a_prompt_is_recorded_even_before_the_record_says_so() {
        let turn = [
            event(Seq::new(1), prompt("Fix it")),
            event(Seq::new(2), failed_request(None)),
            event(Seq::new(3), turn_ended()),
        ];
        let failed = AtWork { retry: Some(Seq::new(2)), ..AtWork::default() };
        let retried = log(turn.clone().into_iter().chain([event(Seq::new(4), prompt("Continue"))]));
        // The failed turn is on a page that isn't loaded.
        let elsewhere = log([event(Seq::new(4), prompt("Continue"))]);

        assert_eq!(failed.retry_at(&log(turn.clone())), Some(Seq::new(2)));
        assert_eq!(AtWork::default().retry_at(&log(turn)), None);
        assert_eq!(failed.retry_at(&retried), None);
        assert_eq!(failed.retry_at(&elsewhere), None);
    }
}
