use std::sync::Arc;
use std::time::Duration;

use client_core::prompt_cache::{cache_worth_telling, idle_cache};
use client_core::records::{Snapshot, subagent_named};
use client_core::tool_servers::ToolServerNames;
use client_ui::LiveChip;
use gpui_kit::{Context, SharedString, Task};
use protocol::model::{
    AgentDescription, Follow, FollowOf, PromptCache, Seq, Session, SetupStatus, Subagent, SubagentId, SubagentStatus,
    WaitRead, WorkspaceStatus,
};

use super::{Transcript, TranscriptEvent};
use crate::rows::Opens;
use crate::task_lines::{self, Work};
use crate::texts::Of;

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
    /// Whether the turn failed, so the agent is stopped short on it, and the request it failed on can be tried again.
    pub(crate) failed: bool,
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
            failed: session.turn_failed(),
            cache: idle_cache(session, cache).filter(|_| !session.status.in_turn()).map(|held| IdleCache {
                cache: held.clone(),
                worth_telling: cache_worth_telling(session, cache).is_some(),
            }),
        }
    }

    /// Ends with the working line while it is, then what's part of its work in the background.
    fn of_subagent(subagent: &Subagent, session: Option<&Session>) -> Self {
        AtWork {
            working: subagent.status == SubagentStatus::Working,
            turn_started_at_ms: Some(subagent.started_at_ms),
            background: session.map_or_else(Vec::new, |session| part_of(Some(&subagent.id), session)),
            reply_seq: Seq::default(),
            failed: false,
            cache: None,
        }
    }
}

/// The background tasks that are part of `subagent`'s work, or of no subagent's, as the chat's tasks are.
fn part_of(subagent: Option<&SubagentId>, session: &Session) -> Vec<Work> {
    session.background_tasks.iter().filter(|task| task.part_of.as_ref() == subagent).filter_map(Work::task).collect()
}

impl Transcript {
    /// Draws every row again if either changed, which only a new connection does.
    pub fn set_agent(&mut self, agent: Option<&AgentDescription>, cx: &mut Context<Self>) {
        let named = agent.map(|agent| SharedString::from(agent.name.clone()));
        let claims = agent.map(|agent| agent.capabilities.clone());
        let changed = {
            let mut m = self.model.borrow_mut();
            let renamed = std::mem::replace(&mut m.agent, named) != m.agent;
            let claims_changed = std::mem::replace(&mut m.kind_claims, claims) != m.kind_claims;
            renamed || claims_changed
        };
        if changed {
            self.list.all_out_of_date();
            cx.notify();
        }
    }

    /// Each is taken only if it changed, so a client can call this whenever its records do. The subagent tab's
    /// transcript takes whether it's at work from its subagent's record, and what that has in the background from the
    /// chat's.
    pub fn records_changed(&mut self, records: &Snapshot, cx: &mut Context<Self>) {
        self.caught_up_again(cx);
        let id = self.session_id.clone();
        let session = records.session(&id);
        if self.model.borrow().alone.is_none()
            && let Some(session) = session
        {
            self.set_session(records, session, cx);
            self.sync_questions(records, session, cx);
        }
        self.set_subagents(records.subagents(&id), cx);
        self.follow_the_subagent(session, cx);
        self.set_proposals(records.proposals(&id), cx);
        self.set_replies_heard(records.replies_heard(&id), cx);
        self.set_tool_servers(&records.tool_server_names(&id), cx);
        self.set_chips(records, cx);
        self.set_starts(records, cx);
        self.references.links.records_changed(records, cx);
        if let Some(panel) = self.question() {
            panel.read(cx).links.clone().records_changed(records, cx);
        }
    }

    fn set_chips(&mut self, records: &Snapshot, cx: &mut Context<Self>) {
        let (changed, worktree_changed): (Vec<Seq>, bool) = {
            let mut m = self.model.borrow_mut();
            if self.outline.names_changed(&m.records, records) {
                cx.notify();
            }
            let worktree_changed = m.records.workspace(&self.workspace_id).and_then(|w| w.path.as_deref())
                != records.workspace(&self.workspace_id).and_then(|w| w.path.as_deref());
            m.records = records.clone();
            let mut drawn = m.chips_drawn.borrow_mut();
            let mut changed = Vec::new();
            for ((seq, subject), chip) in drawn.iter_mut() {
                let now = LiveChip::of_subject(records, subject);
                if now != *chip {
                    *chip = now;
                    changed.push(*seq);
                }
            }
            (changed, worktree_changed)
        };
        if worktree_changed {
            self.list.all_out_of_date();
            cx.notify();
        } else {
            for seq in changed {
                self.remeasure(seq, cx);
            }
        }
    }

    /// Takes the tool servers' names if they changed, which only adding, renaming or removing one does, and the agent
    /// saying which it has.
    fn set_tool_servers(&mut self, names: &ToolServerNames, cx: &mut Context<Self>) {
        if self.model.borrow().tool_servers == *names {
            return;
        }
        self.model.borrow_mut().tool_servers.clone_from(names);
        // What's asked in the composer's place names the server its tool is from.
        self.tell_the_panel(cx);
        self.list.all_out_of_date();
        cx.notify();
    }

    pub fn set_session(&mut self, records: &Snapshot, session: &Session, cx: &mut Context<Self>) {
        self.set_agent(records.agents().of(session.agent), cx);
        // What the run claims, which rows are drawn by, changes as a run starts.
        if self.model.borrow().claims != session.agent_capabilities {
            self.model.borrow_mut().claims.clone_from(&session.agent_capabilities);
            self.list.all_out_of_date();
            cx.notify();
        }
        self.follow_approvals(session, cx);
        self.follow_question(cx);
        let at_work = AtWork::of(records, session);
        let replies = {
            let mut m = self.model.borrow_mut();
            if m.at_work == at_work {
                return;
            }
            if m.at_work.working != at_work.working || m.at_work.cache != at_work.cache {
                self.ticking = tick(&at_work, cx);
            }
            // The newest turn's line and card say what the cache holds, and an older one's say nothing of it.
            let replies = [m.at_work.reply_seq, at_work.reply_seq];
            task_lines::forget_gone(&at_work.background, &mut m.folds);
            m.at_work = at_work;
            replies
        };
        for reply in replies {
            self.redraw_reply(reply);
        }
        self.follow_retry();
        // The rest is drawn in the last row, with the streaming tail.
        self.redraw_end();
        cx.notify();
    }

    /// Puts the last row out of date, which draws the chat's end.
    pub(super) fn redraw_end(&self) {
        let rows = self.list.row_count();
        self.list.out_of_date(rows.saturating_sub(1)..rows);
    }

    /// Puts the row of `reply` out of date, if it's loaded. One that isn't loaded isn't drawn either.
    fn redraw_reply(&self, reply: Seq) {
        if let Some(row) = self.log.row_of(reply) {
            self.list.out_of_date(row..row + 1);
        }
    }

    /// Retry makes a card taller. The record, the events and what's sent each change it, and the first two arrive apart
    /// in either order, so it's followed as each changes rather than as a card is drawn.
    pub(super) fn follow_retry(&self) {
        if self.read_only {
            return;
        }
        let mut m = self.model.borrow_mut();
        let now = crate::rows::retry_at(&self.log, &m.at_work).filter(|seq| Some(*seq) != m.retrying_fresh);
        let before = std::mem::replace(&mut m.retry_at, now);
        drop(m);
        if before == now {
            return;
        }
        let rows: Vec<usize> = [before, now].into_iter().flatten().filter_map(|seq| self.log.row_of(seq)).collect();
        for row in rows {
            self.list.out_of_date(row..row + 1);
        }
    }

    /// Named `title` until its record comes.
    pub(crate) fn open_subagent(&self, opens: &Opens, title: String, cx: &mut Context<Self>) {
        let subagent = match opens {
            Opens::Subagent(subagent) => subagent.clone(),
            Opens::StartedBy(call) => self.model.borrow().subagents.subagent_started_by(call),
        };
        cx.emit(TranscriptEvent::OpenSubagent { subagent, title });
    }

    /// A copy that's shared already is the one held.
    fn set_subagents(&mut self, subagents: &[Arc<Subagent>], cx: &mut Context<Self>) {
        let (rows, shown) = {
            let mut m = self.model.borrow_mut();
            // A tab opened on the subagent a call started, before its record came, names it by that call, and the hub
            // follows it by the ID its agent gives it once the agent says it started. Its record names it so.
            let named =
                m.alone.as_ref().and_then(|alone| subagent_named(subagents, alone)).map(|named| named.id.clone());
            if named.is_some() {
                m.alone = named;
            }
            let held = |subagent: &Arc<Subagent>| {
                m.subagents.get(&subagent.id).is_some_and(|held| Arc::ptr_eq(held, subagent))
            };
            let changed: Vec<&Arc<Subagent>> = subagents.iter().filter(|subagent| !held(subagent)).collect();
            if changed.is_empty() {
                return;
            }
            let drawn = m.subagent_rows.borrow();
            let rows: Vec<_> = changed.iter().filter_map(|subagent| drawn.get(&subagent.call).copied()).collect();
            drop(drawn);
            let shown = changed.iter().any(|subagent| m.alone.as_ref() == Some(&subagent.id));
            for subagent in changed {
                if let Some(seq) = m.subagent_rows.borrow().get(&subagent.call)
                    && let Some(previous) = m.subagents.get(&subagent.id)
                {
                    m.outputs.changed(*seq, previous, subagent);
                }
                m.subagents.insert(Arc::clone(subagent));
            }
            (rows, shown)
        };
        for seq in rows {
            self.remeasure(seq, cx);
        }
        // What's asked in the composer's place names the subagent that asks, by its record.
        self.tell_the_panel(cx);
        // The tab draws what its subagent was asked above its first row, and its report in its last. Its last words go
        // once its report says them, from whichever row they're in.
        if shown {
            let tail = self.list.row_count().saturating_sub(1);
            for row in [Of::Head, Of::Foot].into_iter().filter_map(|of| crate::rows::list_row_of(of, tail)) {
                self.list.out_of_date(row..row + 1);
            }
            let repeated = {
                let m = self.model.borrow();
                crate::rows::rows_repeating_report(&self.log, &m)
            };
            for row in repeated {
                self.list.out_of_date(row..row + 1);
            }
        }
        cx.notify();
    }

    fn follow_the_subagent(&mut self, session: Option<&Session>, cx: &mut Context<Self>) {
        {
            let mut m = self.model.borrow_mut();
            let Some(subagent) = m.alone.as_ref().and_then(|alone| m.subagents.get(alone)) else { return };
            let at_work = AtWork::of_subagent(subagent, session);
            if m.at_work == at_work {
                return;
            }
            if m.at_work.working != at_work.working {
                self.ticking = tick(&at_work, cx);
            }
            task_lines::forget_gone(&at_work.background, &mut m.folds);
            m.at_work = at_work;
        }
        self.redraw_end();
        cx.notify();
    }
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
