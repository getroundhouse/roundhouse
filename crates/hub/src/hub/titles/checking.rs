//! The hub always names new chats. A newer completed turn supersedes its chat's old check. A workspace has
//! one timer and at most one call in progress, regardless of how many chats change their titles.
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use protocol::attachment::Attachment;
use protocol::client::ApiError;
use protocol::event::titles::{ChatTitleCheck, Reason};
use protocol::model::{AgentKind, ChatId, RunId, Seq, Title, WorkspaceId};
use tokio::sync::{Mutex as AsyncMutex, Semaphore};
use tokio::time::Instant;
use tracing::{Instrument as _, warn};

use super::requests::ChatWork;
use crate::hub::{ChatKey, Hub};
use crate::jobs::{Ended, JobKind, Jobs, Limits};
use crate::store::titles::decisions::{Attempt, ChatAttempt, WorkspaceAttempt};
use crate::store::titles::updates::{ChatInput, TitleAuthor};
use crate::store::{Schedule, Store, StoreError};

const GROUP: Duration = Duration::from_secs(15);
const BETWEEN: Duration = Duration::from_secs(120);

// Allow a slow model two minutes and the chat owner five seconds to commit its result.
pub(super) const CHECK: Limits = Limits { work: Duration::from_secs(120), after: Duration::from_secs(5) };

pub(in crate::hub) struct Updates {
    initial: Jobs<ChatId>,
    active: Mutex<Option<Active>>,
    pub(super) calls: Semaphore,
}

struct Active {
    chats: Jobs<ChatId>,
    workspaces: Jobs<WorkspaceId>,
    batches: HashMap<WorkspaceId, Arc<Mutex<Batch>>>,
}

impl Drop for Active {
    fn drop(&mut self) {
        self.chats.stop();
        self.workspaces.stop();
    }
}

impl Default for Updates {
    fn default() -> Self {
        Self { initial: Jobs::new(), active: Mutex::new(None), calls: Semaphore::new(4) }
    }
}

impl Updates {
    pub(in crate::hub) fn stop(&self) {
        self.initial.stop();
        self.enable(false);
    }

    pub(in crate::hub) fn enable(&self, enable: bool) {
        let mut active = self.active.lock();
        if enable != active.is_some() {
            *active = enable.then(|| Active { chats: Jobs::new(), workspaces: Jobs::new(), batches: HashMap::new() });
        }
    }
}

#[derive(Default)]
struct Batch {
    waiting: bool,
    next: Option<Instant>,
    changes: HashMap<ChatId, (Option<Title>, Option<Title>)>,
}

impl Batch {
    /// Only the first change schedules a job. Later ones join it without moving its deadline.
    fn changed(&mut self, id: &ChatId, before: Option<Title>, now: Option<Title>, at: Instant) -> Option<Instant> {
        let change = self.changes.entry(id.clone()).or_insert((before, None));
        change.1 = now;
        if change.0 == change.1 {
            self.changes.remove(id);
        }
        if self.waiting {
            return None;
        }
        self.waiting = true;
        Some((at + GROUP).max(self.next.unwrap_or(at)))
    }

    fn start(&mut self, now: Instant) -> Option<u64> {
        self.waiting = false;
        if self.changes.is_empty() {
            return None;
        }
        let changed = self.changes.len() as u64;
        self.changes.clear();
        self.next = Some(now + BETWEEN);
        Some(changed)
    }
}

impl<I, A> Attempt<I, A> {
    fn new(evidence: I) -> Self {
        Self { evidence, reply: Err(Reason::RequestFailed) }
    }

    fn finish(mut self, ended: &Ended) -> Self {
        self.reply = match ended {
            Ended::Overran { .. } => Err(Reason::TimedOut),
            Ended::CalledOff { .. } => Err(Reason::NewTurn),
            Ended::Panicked { .. } => Err(Reason::RequestFailed),
            Ended::Finished => self.reply,
        };
        self
    }
}

fn elapsed_ms(start: Instant) -> u64 {
    u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX)
}

impl Hub {
    pub(super) fn first_title(
        self: &Arc<Self>,
        chat: &ChatKey,
        author: TitleAuthor,
        input: ChatInput,
        images: Vec<(ChatId, Attachment)>,
        name_workspace: bool,
    ) {
        let work = ChatWork::First { input: Box::new(input), images, workspace: name_workspace };
        self.start_check(chat, author.agent, author, work, &self.title_updates.initial);
    }

    pub(crate) async fn turn_to_title(
        self: &Arc<Self>,
        chat: &ChatKey,
        agent: AgentKind,
        end: Seq,
        run: Option<RunId>,
    ) {
        if self.title_updates.active.lock().is_none() {
            return;
        }
        let id = chat.chat_id.clone();
        let author = match self.blocking(move |store| store.title_author(&id)).await {
            Ok(author) => author,
            Err(error) => {
                warn!(name: "title.unchecked", chat_id = %chat.chat_id, code = ?error.code, "Couldn't read the title source");
                return;
            }
        };
        let state = self.title_updates.active.lock();
        let Some(active) = state.as_ref() else { return };
        active.chats.call_off(&chat.chat_id);
        self.start_check(chat, agent, author, ChatWork::Turn { end, run }, &active.chats);
    }

    fn start_check(
        self: &Arc<Self>,
        chat: &ChatKey,
        agent: AgentKind,
        author: TitleAuthor,
        input: ChatWork,
        jobs: &Jobs<ChatId>,
    ) {
        let (kind, turn, run, name_workspace) = match &input {
            ChatWork::First { workspace, .. } => (JobKind::FirstTitle, None, None, *workspace),
            ChatWork::Turn { end, run } => (JobKind::CheckTitle, Some(*end), *run, false),
        };
        let event = || ChatTitleCheck::new(agent, author.source, turn);
        let id = chat.chat_id.clone();
        let workspace = chat.workspace_id.clone();
        let on = author.login.filter(|_| agent != AgentKind::Unknown);
        let pending = Arc::new(AsyncMutex::new(ChatAttempt::new(event())));
        let start = Instant::now();
        let hub = Arc::downgrade(self);
        let progress = pending.clone();
        let worker = hub.clone();
        let work = async move {
            let Some(hub) = worker.upgrade() else { return };
            let mut attempt = progress.lock().await;
            attempt.reply = match on {
                Some(on) => hub.check_chat(&workspace, id, on, input, &mut attempt.evidence).await,
                None => Err(Reason::Unavailable),
            };
        };
        let id = chat.chat_id.clone();
        let after = move |ended| async move {
            let Some(hub) = hub.upgrade() else { return };
            let Some(progress) = Arc::into_inner(pending) else { return };
            let mut attempt = progress.into_inner().finish(&ended);
            attempt.evidence.check.duration_ms = elapsed_ms(start);
            hub.save_check(id, "chat", move |store, chat| store.apply_chat_title(chat, run, name_workspace, attempt))
                .await;
        };
        if jobs.start(kind, chat.chat_id.clone(), CHECK, work, after).is_err() {
            // The announcer is on the chat's task, so it can't wait for its own commit.
            let busy = ChatAttempt { evidence: event(), reply: Err(Reason::Busy) };
            let save = self.clone().save_check(chat.chat_id.clone(), "chat", move |store, chat| {
                store.apply_chat_title(chat, run, name_workspace, busy)
            });
            tokio::spawn(save.instrument(crate::spans::chat(&chat.workspace_id, &chat.chat_id)));
        }
    }

    pub(crate) fn chat_title_changed(self: &Arc<Self>, chat: &ChatKey, previous: Option<Title>, title: Option<Title>) {
        let mut state = self.title_updates.active.lock();
        let Some(active) = state.as_mut() else { return };
        let now = Instant::now();
        // A job holds the batch until it ends. Keep its cooldown across jobs, even if the title didn't change.
        active.batches.retain(|_, b| Arc::strong_count(b) > 1 || b.lock().next.is_some_and(|at| at > now));
        let id = chat.workspace_id.clone();
        if active.batches.len() >= JobKind::CheckTitle.at_once() && !active.batches.contains_key(&id) {
            return;
        }
        let batch = active.batches.entry(id.clone()).or_default().clone();
        let Some(due) = batch.lock().changed(&chat.chat_id, previous, title, now) else { return };
        let hub = Arc::downgrade(self);
        let origin = chat.chat_id.clone();
        let timer = batch.clone();
        let pending = Arc::new(AsyncMutex::new(None));
        let progress = pending.clone();
        let worker = hub.clone();
        let workspace = id.clone();
        let work = async move {
            #[expect(
                clippy::disallowed_methods,
                reason = "group chat changes and enforce the workspace check interval"
            )]
            tokio::time::sleep_until(due).await;
            let Some(hub) = worker.upgrade() else { return };
            let Ok(_permit) = hub.title_updates.calls.acquire().await else { return };
            let mut slot = progress.lock().await;
            let Some(changed) = timer.lock().start(Instant::now()) else { return };
            let (_, progress) = slot.insert((changed, WorkspaceAttempt::new(None)));
            progress.reply = hub.check_workspace(&workspace, &mut progress.evidence).await;
        };
        let after = move |ended| async move {
            let Some(hub) = hub.upgrade() else { return };
            let Some(slot) = Arc::into_inner(pending) else { return };
            // A timeout while waiting for a call slot still consumes this batch.
            let (changed, progress) = match slot.into_inner() {
                Some(pair) => pair,
                None if ended == Ended::Finished => return,
                None => {
                    let Some(changed) = batch.lock().start(Instant::now()) else { return };
                    (changed, WorkspaceAttempt::new(None))
                }
            };
            let attempt = progress.finish(&ended);
            let duration = elapsed_ms(due);
            hub.save_check(origin, "workspace", move |store, chat| {
                store.apply_workspace_title(chat, &id, changed, duration, attempt)
            })
            .await;
        };
        let limits = Limits { work: CHECK.work + (due - now), ..CHECK };
        if active.workspaces.start(JobKind::CheckTitle, chat.workspace_id.clone(), limits, work, after).is_err() {
            active.batches.remove(&chat.workspace_id);
        }
    }

    async fn save_check(
        self: Arc<Self>,
        id: ChatId,
        target: &'static str,
        change: impl FnOnce(&Store, &mut Schedule) -> Result<(), StoreError> + Send + 'static,
    ) {
        let saved = match self.scheduler(&id).await {
            Ok(owner) => owner.change(change).await,
            Err(error) => Err(error),
        };
        if let Err(error) = saved {
            warn!(name: "title.unchecked", chat_id = %id, target, code = ?ApiError::from(error).code, "Couldn't record a title check");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ten_changes_share_one_deadline_and_an_undo_leaves_nothing_to_check() {
        let mut batch = Batch::default();
        let start = Instant::now();
        let a = Some(Title::typed("Import CSV").unwrap());
        let b = Some(Title::typed("Export CSV").unwrap());
        for i in 0..10 {
            let due = batch.changed(&format!("chat-{i}").into(), a.clone(), b.clone(), start + Duration::from_secs(i));
            assert_eq!(due, (i == 0).then_some(start + Duration::from_secs(15)));
        }
        let first = start + GROUP;
        assert_eq!(batch.start(first).unwrap(), 10);
        let id = "chat-0".into();
        assert_eq!(batch.changed(&id, b.clone(), a.clone(), first + GROUP), Some(first + Duration::from_secs(120)));
        assert_eq!(batch.changed(&id, a, b, first + GROUP + GROUP), None);
        assert!(batch.start(first + BETWEEN).is_none());
    }
}
