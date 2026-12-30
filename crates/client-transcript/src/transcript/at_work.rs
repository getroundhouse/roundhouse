use std::time::Duration;

use client_core::prompt_cache::{cache_worth_telling, idle_cache};
use client_core::records::Snapshot;
use client_ui::LiveChip;
use gpui_kit::{Context, Task};
use protocol::client::background::{BackgroundWork, OpenFollow};
use protocol::client::chat_controls::{ChatControlState, ChatStatus};
use protocol::client::chats::ChatMeta;
use protocol::model::{
    ChatId, FollowOf, PromptCache, Seq, SetupStatus, Subagent, SubagentId, SubagentStatus, WaitRead, WorkspaceStatus,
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
pub(crate) struct FollowStatus {
    pub(crate) follow: OpenFollow,
    pub(crate) read: Option<WaitRead>,
    pub(crate) destination: Option<(LiveChip, &'static str)>,
}

impl FollowStatus {
    fn of(chat: &ChatId, follow: &OpenFollow, records: &Snapshot) -> Self {
        let destination = match &follow.of {
            FollowOf::Chat { chat } => LiveChip::of_chat(records, chat).map(|chip| (chip, "")),
            FollowOf::Start { workspace } => start_progress(records, workspace),
            FollowOf::PullRequests(_) | FollowOf::Unknown => None,
        };
        Self { follow: follow.clone(), read: records.wait_read(chat, &follow.id), destination }
    }
}

/// Setup can finish unsuccessfully and still leave a prompt to deliver.
fn start_progress(records: &Snapshot, id: &protocol::model::WorkspaceId) -> Option<(LiveChip, &'static str)> {
    let workspace = records.workspace(id)?;
    let stage = if workspace.status == WorkspaceStatus::Creating {
        "creating workspace"
    } else if workspace.setup == SetupStatus::Running {
        "setting up"
    } else if !workspace.activity.has_chats {
        "starting chat"
    } else {
        "sending prompt"
    };
    Some((LiveChip::of_workspace(records, id)?, stage))
}

impl AtWork {
    pub(super) fn of(
        records: &Snapshot,
        chat: &ChatControlState,
        meta: Option<&ChatMeta>,
        work: &BackgroundWork,
    ) -> Self {
        let cache = records.conversation_cache(&chat.id);
        let mut background = part_of(None, work);
        background.extend(work.follows.iter().map(|follow| Work::Follow(FollowStatus::of(&chat.id, follow, records))));
        AtWork {
            working: matches!(
                chat.activity.status,
                ChatStatus::Starting | ChatStatus::Working | ChatStatus::Preparing | ChatStatus::Stopping(false)
            ),
            turn_started_at_ms: chat.activity.turn_started_at_ms,
            background,
            reply_seq: meta.map_or_default(|m| m.reading.reply_seq),
            cache: meta.and_then(|meta| {
                idle_cache(chat, cache).filter(|_| !chat.in_turn()).map(|held| IdleCache {
                    cache: held.clone(),
                    worth_telling: cache_worth_telling(chat, meta, cache).is_some(),
                })
            }),
        }
    }

    /// Ends with the working line while it is, then what's part of its work in the background.
    pub(super) fn of_subagent(subagent: &Subagent, work: &BackgroundWork) -> Self {
        AtWork {
            working: subagent.status == SubagentStatus::Working,
            turn_started_at_ms: Some(subagent.started_at_ms),
            background: part_of(Some(&subagent.id), work),
            reply_seq: Seq::default(),
            cache: None,
        }
    }
}

/// The background tasks that are part of `subagent`'s work, or of no subagent's, as the chat's tasks are.
fn part_of(subagent: Option<&SubagentId>, work: &BackgroundWork) -> Vec<Work> {
    work.tasks.iter().filter(|task| task.part_of.as_ref() == subagent).filter_map(Work::task).collect()
}

#[cfg(test)]
#[test]
fn the_chat_shows_the_follow_once_and_only_the_subagent_shows_its_command() {
    use protocol::event::{AgentTask, TaskKind};
    use protocol::fixtures::{open_chat, pull_request_wait, subagent};

    let child = subagent("child");
    let command = AgentTask { part_of: Some(child.id.clone()), ..AgentTask::new("build", TaskKind::Command) };
    let work = BackgroundWork {
        tasks: vec![command.clone(), AgentTask::new("check", TaskKind::Wait)],
        follows: vec![pull_request_wait("check").into()],
    };
    let chat = AtWork::of(&Snapshot::default(), &open_chat("s"), None, &work);
    assert!(matches!(&chat.background[..], [Work::Follow(status)] if status.follow == work.follows[0]));
    let tab = AtWork::of_subagent(&child, &work);
    assert_eq!(tab.background, [Work::task(&command).unwrap()]);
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
            if this.update(cx, |transcript, cx| transcript.redraw(reply, cx)).is_err() {
                return;
            }
        }
    }))
}
