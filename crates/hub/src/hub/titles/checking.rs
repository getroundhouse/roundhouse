//! The hub owns optional checks. A newer completed turn supersedes its chat's old check. A workspace has
//! one timer and at most one call in progress, regardless of how many chats change their titles.
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use protocol::client::{ApiError, HubNotice};
use protocol::model::{AccountSource, AgentKind, Seq, Session, SessionId, Title, WorkspaceId};
use protocol::prompt::ModelSelection;
use protocol::worker::one_off::{CheckTitle, OneOffsClient, TitleReply};
use tokio::sync::Semaphore;
use tokio::time::Instant;
use tracing::warn;

use super::answers;
use crate::hub::{Hub, ModelContext};
use crate::jobs::{JobKind, Jobs, Limits};
use crate::store::titles::updates::{can_update, can_update_workspace};
use crate::store::{SessionLogin, Store};
use crate::worker_link::worker_calls;

worker_calls!(OneOffsClient {
    CheckTitle => check_title -> TitleReply,
});

const GROUP: Duration = Duration::from_secs(15);
const BETWEEN: Duration = Duration::from_secs(120);

pub(super) const CHECK: Limits = Limits { work: Duration::from_secs(120), after: Duration::from_secs(1) };

pub(in crate::hub) struct Updates {
    pub(super) initial: Jobs<SessionId>,
    active: Mutex<Option<Active>>,
    pub(super) calls: Semaphore,
}

struct Active {
    chats: Jobs<SessionId>,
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

    pub(super) fn enabled(&self) -> bool {
        self.active.lock().is_some()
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
    changes: HashMap<SessionId, (Option<Title>, Option<Title>)>,
}

impl Batch {
    /// Only the first change schedules a job. Later ones join it without moving its deadline.
    fn changed(&mut self, id: &SessionId, before: Option<Title>, now: Option<Title>, at: Instant) -> Option<Instant> {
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

    fn start(&mut self, now: Instant) -> bool {
        self.waiting = false;
        if self.changes.is_empty() {
            return false;
        }
        self.changes.clear();
        self.next = Some(now + BETWEEN);
        true
    }
}

impl Hub {
    pub(crate) fn turn_to_title(self: &Arc<Self>, chat: &Session, agent: AgentKind, end: Seq) {
        if !can_update(chat.title_source)
            || matches!(agent, AgentKind::Unknown)
            || matches!(chat.account_source, Some(AccountSource::Unknown))
            || chat.agent != agent
            || chat.reply_seq != end
            || !chat.is_open()
        {
            return;
        }
        let state = self.title_updates.active.lock();
        let Some(active) = state.as_ref() else { return };
        let id = chat.id.clone();
        let (workspace, on) = (chat.workspace_id.clone(), SessionLogin::of_record(chat));
        let hub = Arc::downgrade(self);
        let work = async move {
            let Some(hub) = hub.upgrade() else { return };
            if let Err(e) = hub.check_chat(&workspace, &id, agent, end, on).await {
                warn!(name: "title.chat_unchecked", session_id = %id, code = ?e.code, "Couldn't check a chat title");
            }
        };
        // The chat announces completed turns in order. Only its latest reply can still change the title.
        active.chats.call_off(&chat.id);
        let _ = active.chats.start(JobKind::CheckTitle, chat.id.clone(), CHECK, work, |_| async {});
    }

    pub(super) fn chat_title_changed(self: &Arc<Self>, chat: &Session, previous: Option<Title>) {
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
        let Some(due) = batch.lock().changed(&chat.id, previous, chat.title.clone(), now) else { return };
        let hub = Arc::downgrade(self);
        let work = async move {
            #[expect(
                clippy::disallowed_methods,
                reason = "group chat changes and enforce the workspace check interval"
            )]
            tokio::time::sleep_until(due).await;
            let Some(hub) = hub.upgrade() else { return };
            let Ok(_permit) = hub.title_updates.calls.acquire().await else { return };
            if batch.lock().start(Instant::now())
                && let Err(e) = hub.check_workspace(&id).await
            {
                warn!(name: "title.workspace_unchecked", workspace_id = %id, code = ?e.code, "Couldn't check a workspace title");
            }
        };
        let limits = Limits { work: CHECK.work + (due - now), ..CHECK };
        let _ = active.workspaces.start(JobKind::CheckTitle, chat.workspace_id.clone(), limits, work, |_| async {});
    }

    async fn title_selection(
        self: &Arc<Self>,
        context: ModelContext,
        agent: Option<AgentKind>,
    ) -> Result<Option<ModelSelection>, ApiError> {
        let prefs = self.blocking(Store::model_preferences).await?;
        let Some(mut level) = prefs.levels.first().cloned() else { return Ok(None) };
        if let Some(agent) = agent {
            level.choices.retain(|c| c.agent == agent);
        }
        if level.choices.is_empty() {
            return Ok(None);
        }
        self.choose_level(context, &prefs, &level, None).await.map(Some)
    }

    async fn check_chat(
        self: &Arc<Self>,
        workspace: &WorkspaceId,
        id: &SessionId,
        agent: AgentKind,
        end: Seq,
        on: SessionLogin,
    ) -> Result<(), ApiError> {
        let Ok(_permit) = self.title_updates.calls.acquire().await else { return Ok(()) };
        let key = id.clone();
        let Some(input) = self.blocking(move |store| store.chat_title_input(&key, agent, end)).await? else {
            return Ok(());
        };
        let Some(selection) = self.title_selection(ModelContext::Session(id.clone()), Some(agent)).await? else {
            return Ok(());
        };
        let Some(context) = serde_json::to_string(&input).ok() else { return Ok(()) };
        let raw = self.ask_for_update(workspace, on, selection, answers::CHAT, context).await?;
        let Some((title, task)) = answers::chat(&raw, input.task) else { return Ok(()) };
        let key = id.clone();
        // A newer turn can stop waiting for us while the writer is committing. Announce what it saved even then.
        let hub = self.clone();
        self.blocking(move |store| {
            let changed = store.apply_chat_title(&key, agent, end, &input.before, title.as_ref(), &task)?;
            if let Some(chat) = changed {
                hub.chat_title_changed(&chat, input.before.title);
                hub.notify(HubNotice::Session(chat));
            }
            Ok(())
        })
        .await
    }

    async fn check_workspace(self: &Arc<Self>, workspace: &WorkspaceId) -> Result<(), ApiError> {
        if !can_update_workspace(&self.workspace(workspace).await?) {
            return Ok(());
        }
        let Some(selection) = self.title_selection(ModelContext::Workspace(workspace.clone()), None).await? else {
            return Ok(());
        };
        let agent = selection.agent;
        let key = workspace.clone();
        let Some(input) = self.blocking(move |store| store.workspace_title_input(&key, agent)).await? else {
            return Ok(());
        };
        let Some(context) = serde_json::to_string(&input).ok() else { return Ok(()) };
        let raw = self.ask_for_update(workspace, SessionLogin::NoneYet, selection, answers::WORKSPACE, context).await?;
        let Some(title) = answers::workspace(&raw) else { return Ok(()) };
        let key = workspace.clone();
        let hub = self.clone();
        self.blocking(move |store| {
            if let Some(changed) = store.apply_workspace_title(&key, agent, &input, &title)? {
                hub.notify(HubNotice::Workspace(changed));
            }
            Ok(())
        })
        .await
    }

    async fn ask_for_update(
        self: &Arc<Self>,
        workspace: &WorkspaceId,
        on: SessionLogin,
        selection: ModelSelection,
        instructions: &str,
        context: String,
    ) -> Result<String, ApiError> {
        let link = self.ensure_worker(workspace).await?;
        let login = self.login_for(selection.agent, on).await?.map(|handed| handed.login);
        let cli_source = self.cli_source(workspace, selection.agent).await?;
        let reply = link
            .call(CheckTitle { cli_source, selection, instructions: instructions.trim().to_owned(), context, login })
            .await?;
        Ok(reply.title)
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
        assert!(batch.start(first));
        let id = "chat-0".into();
        assert_eq!(batch.changed(&id, b.clone(), a.clone(), first + GROUP), Some(first + Duration::from_secs(120)));
        assert_eq!(batch.changed(&id, a, b, first + GROUP + GROUP), None);
        assert!(!batch.start(first + BETWEEN));
    }
}
