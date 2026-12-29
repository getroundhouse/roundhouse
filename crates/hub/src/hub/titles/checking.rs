//! The hub owns optional checks. A newer completed turn supersedes its chat's old check. A workspace has
//! one timer and at most one call in progress, regardless of how many chats change their titles.
use std::collections::HashMap;
use std::sync::{Arc, Weak};
use std::time::Duration;

use parking_lot::Mutex;
use protocol::client::{ApiError, HubNotice};
use protocol::model::{AccountSource, AgentKind, Seq, Session, SessionId, Title, WorkspaceId};
use protocol::prompt::ModelSelection;
use protocol::worker::one_off::{CheckTitle, OneOffsClient, TitleReply, TitleScope};
use tokio::sync::Semaphore;
use tokio::task::AbortHandle;
use tokio::time::{Instant, timeout_at};
use tracing::{Instrument as _, warn};

use super::answers;
use crate::hub::{Hub, ModelContext};
use crate::store::titles::updates::can_update;
use crate::store::{SessionLogin, Store};
use crate::worker_link::worker_calls;

worker_calls!(OneOffsClient {
    CheckTitle => check_title -> TitleReply,
});

const GROUP: Duration = Duration::from_secs(15);
const BETWEEN: Duration = Duration::from_secs(120);

// A burst of completed turns mustn't queue an unbounded number of model calls. At capacity, keep
// replacing obsolete checks and grouping changes. A new chat or workspace can try on its next change.
const CHAT_LIMIT: usize = 64;
const WORKSPACE_LIMIT: usize = 64;
const CALL_LIMIT: usize = 4;
// Include the wait for a call slot, model discovery and the worker in the same budget.
const CHECK_WITHIN: Duration = Duration::from_secs(120);

pub(in crate::hub) struct Updates {
    active: Mutex<Option<Active>>,
    calls: Semaphore,
}

#[derive(Default)]
struct Active {
    chats: HashMap<SessionId, (Seq, AbortHandle)>,
    workspaces: HashMap<WorkspaceId, (Batch, AbortHandle)>,
}

impl Active {
    fn accepts(&self, id: &SessionId, end: Seq) -> bool {
        match self.chats.get(id) {
            Some((through, _)) => end > *through,
            None => self.chats.len() < CHAT_LIMIT,
        }
    }
}

impl Drop for Active {
    fn drop(&mut self) {
        for (_, task) in self.chats.values() {
            task.abort();
        }
        for (_, task) in self.workspaces.values() {
            task.abort();
        }
    }
}

impl Default for Updates {
    fn default() -> Self {
        Self { active: Mutex::new(None), calls: Semaphore::new(CALL_LIMIT) }
    }
}

impl Updates {
    pub(super) fn enabled(&self) -> bool {
        self.active.lock().is_some()
    }

    pub(in crate::hub) fn enable(&self, enable: bool) {
        let mut active = self.active.lock();
        if enable != active.is_some() {
            *active = enable.then(Active::default);
        }
    }
}

#[derive(Default)]
struct Batch {
    first: Option<Instant>,
    next: Option<Instant>,
    changes: HashMap<SessionId, (Option<Title>, Option<Title>)>,
}

impl Batch {
    fn changed(&mut self, id: &SessionId, before: Option<Title>, now: Option<Title>, at: Instant) {
        self.first.get_or_insert(at);
        let change = self.changes.entry(id.clone()).or_insert((before, None));
        change.1 = now;
        if change.0 == change.1 {
            self.changes.remove(id);
        }
    }

    fn due(&self) -> Option<Instant> {
        let grouped = self.first.map(|at| at + GROUP);
        grouped.max(self.next)
    }

    fn start(&mut self, now: Instant) -> bool {
        self.first = None;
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
        let mut state = self.title_updates.active.lock();
        let Some(active) = state.as_mut() else { return };
        if !active.accepts(&chat.id, end) {
            return;
        }
        let deadline = Instant::now() + CHECK_WITHIN;
        let id = chat.id.clone();
        let (workspace, on) = (chat.workspace_id.clone(), SessionLogin::of_record(chat));
        let hub = Arc::downgrade(self);
        let task = tokio::spawn(
            async move {
                let Some(hub) = hub.upgrade() else { return };
                let check = hub.check_chat(&workspace, &id, agent, end, on);
                match timeout_at(deadline, check).await {
                    Ok(Ok(())) => {}
                    Ok(Err(e)) => warn!(name: "title.chat_unchecked", session_id = %id, code = ?e.code, "Couldn't check a chat title"),
                    Err(_) => warn!(name: "title.chat_timeout", session_id = %id, "Timed out checking a chat title"),
                }
                if let Some(active) = hub.title_updates.active.lock().as_mut()
                    && active.chats.get(&id).is_some_and(|(through, _)| *through == end)
                {
                    active.chats.remove(&id);
                }
            }
            .in_current_span(),
        );
        if let Some((_, prior)) = active.chats.insert(chat.id.clone(), (end, task.abort_handle())) {
            prior.abort();
        }
    }

    pub(super) fn chat_title_changed(self: &Arc<Self>, chat: &Session, previous: Option<Title>) {
        let mut state = self.title_updates.active.lock();
        let Some(active) = state.as_mut() else { return };
        let id = chat.workspace_id.clone();
        if active.workspaces.len() >= WORKSPACE_LIMIT && !active.workspaces.contains_key(&id) {
            return;
        }
        let (batch, _) = active.workspaces.entry(id.clone()).or_insert_with(|| {
            let task = tokio::spawn(check_batches(Arc::downgrade(self), id).in_current_span());
            (Batch::default(), task.abort_handle())
        });
        batch.changed(&chat.id, previous, chat.title.clone(), Instant::now());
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
        let raw = self.ask_for_update(workspace, on, selection, TitleScope::Chat, context).await?;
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
        let Some(selection) = self.title_selection(ModelContext::Workspace(workspace.clone()), None).await? else {
            return Ok(());
        };
        let agent = selection.agent;
        let key = workspace.clone();
        let Some(input) = self.blocking(move |store| store.workspace_title_input(&key, agent)).await? else {
            return Ok(());
        };
        let Some(context) = serde_json::to_string(&input).ok() else { return Ok(()) };
        let raw =
            self.ask_for_update(workspace, SessionLogin::NoneYet, selection, TitleScope::Workspace, context).await?;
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
        scope: TitleScope,
        context: String,
    ) -> Result<String, ApiError> {
        let link = self.ensure_worker(workspace).await?;
        let login = self.login_for(selection.agent, on).await?.map(|handed| handed.login);
        let cli_source = self.cli_source(workspace, selection.agent).await?;
        let reply = link.call(CheckTitle { cli_source, selection, scope, context, login }).await?;
        Ok(reply.title)
    }
}

/// Retain an idle batch only through the minimum interval. Sleeping for it mustn't keep a hub alive.
async fn check_batches(owner: Weak<Hub>, id: WorkspaceId) {
    loop {
        let due = {
            let Some(hub) = owner.upgrade() else { return };
            let mut state = hub.title_updates.active.lock();
            let Some(active) = state.as_mut() else { return };
            let Some((batch, task)) = active.workspaces.get(&id) else { return };
            if task.id() != tokio::task::id() {
                return;
            }
            if batch.changes.is_empty() && batch.next.is_none_or(|next| next <= Instant::now()) {
                active.workspaces.remove(&id);
                return;
            }
            batch.due().unwrap_or_else(Instant::now)
        };
        #[expect(clippy::disallowed_methods, reason = "group chat changes and enforce the workspace check interval")]
        tokio::time::sleep_until(due).await;
        let Some(hub) = owner.upgrade() else { return };
        let deadline = due + CHECK_WITHIN;
        let permit = timeout_at(deadline, hub.title_updates.calls.acquire()).await;
        {
            let mut state = hub.title_updates.active.lock();
            let Some((batch, task)) = state.as_mut().and_then(|a| a.workspaces.get_mut(&id)) else { return };
            if task.id() != tokio::task::id() {
                return;
            }
            let now = Instant::now();
            if batch.due().is_some_and(|at| at > now) || !batch.start(now) {
                continue;
            }
        }
        let Ok(Ok(_permit)) = permit else { continue };
        match timeout_at(deadline, hub.check_workspace(&id)).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                warn!(name: "title.workspace_unchecked", workspace_id = %id, code = ?e.code, "Couldn't check a workspace title");
            }
            Err(_) => {
                warn!(name: "title.workspace_timeout", workspace_id = %id, "Timed out checking a workspace title");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_full_queue_accepts_only_newer_turns_of_chats_already_waiting() {
        let mut active = Active::default();
        let waiting = tokio::spawn(std::future::pending::<()>());
        for i in 0..CHAT_LIMIT {
            let id = format!("chat-{i}").into();
            assert!(active.accepts(&id, Seq::new(2)));
            active.chats.insert(id, (Seq::new(2), waiting.abort_handle()));
        }
        let id = "chat-0".into();
        assert!(!active.accepts(&"another-chat".into(), Seq::FIRST));
        assert!(!active.accepts(&id, Seq::FIRST));
        assert!(!active.accepts(&id, Seq::new(2)));
        assert!(active.accepts(&id, Seq::new(3)));
        drop(active);
        assert!(waiting.await.unwrap_err().is_cancelled());
    }

    #[test]
    fn ten_changes_share_one_deadline_and_an_undo_leaves_nothing_to_check() {
        let mut batch = Batch::default();
        let start = Instant::now();
        let a = Some(Title::typed("Import CSV").unwrap());
        let b = Some(Title::typed("Export CSV").unwrap());
        for i in 0..10 {
            batch.changed(&format!("chat-{i}").into(), a.clone(), b.clone(), start + Duration::from_secs(i));
            assert_eq!(batch.due(), Some(start + Duration::from_secs(15)));
        }
        let first = start + GROUP;
        assert!(batch.start(first));
        let id = "chat-0".into();
        batch.changed(&id, b.clone(), a.clone(), first + GROUP);
        assert_eq!(batch.due(), Some(first + Duration::from_secs(120)));
        batch.changed(&id, a, b, first + GROUP + GROUP);
        assert!(!batch.start(first + BETWEEN));
    }
}
