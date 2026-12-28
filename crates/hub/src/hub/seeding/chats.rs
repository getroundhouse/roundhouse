//! Chats and what's in them, with the times a test chooses, told of as the hub tells of each.

use std::sync::Arc;

use protocol::client::{ApiError, HubNotice};
use protocol::event::{EventBody, SessionEvent};
use protocol::model::{Ending, Follow, MessageId, Seq, Session, SessionId, SettledBy, Subagent, WorkspaceId};
use protocol::tail::Tail;
use protocol::worker::sessions::{LiveOutput, SessionsClient};
use tokio::sync::watch;

use super::super::{Hub, WorkerLinkV7};
use crate::scheduling::SessionHandle;
use crate::store::{StoreError, StoredSession};

impl Hub {
    /// Makes the chat with `events` in it at the times given, and its workspace last worked in at
    /// `workspace_active_at_ms`. The chat's own activity is as its record says, whatever its events would note.
    pub async fn seed_chat(
        self: &Arc<Self>,
        stored: &StoredSession,
        events: &[(i64, EventBody)],
        workspace_active_at_ms: Option<i64>,
    ) -> Result<Vec<SessionEvent>, ApiError> {
        let (writing, events) = (stored.clone(), events.to_vec());
        let (seeded, session) = self
            .blocking(move |store| {
                let session = &writing.session;
                store.insert_session(&writing, None)?;
                let seeded = if events.is_empty() { Vec::new() } else { store.seed_events(&session.id, &events)? };
                let workspaces = [(&session.workspace_id, workspace_active_at_ms)];
                store.seed_activity(&workspaces, &[(&session.id, session.user_active_at_ms)])?;
                Ok((seeded, store.get_session(&session.id)?.session))
            })
            .await?;
        let made = self.seed_session_update(&session).await?;
        self.told_of_chat_made(made).await;
        Ok(seeded)
    }

    /// Writes every column of the chat's record as it's given, with the schedule that goes with it. The chat is up to
    /// date once its worker has said the same and [`Self::connect_seeded_chat`] has returned.
    pub async fn seed_session_update(self: &Arc<Self>, session: &Session) -> Result<Session, ApiError> {
        let writing = session.clone();
        let chat = self.scheduled_session(&session.id).await?;
        Ok(chat
            .change(move |store, chat| {
                store.seed_session(chat, &writing)?;
                Ok(store.get_session(&writing.id)?.session)
            })
            .await?)
    }

    /// Has the chat leave its worker, if it's open, so what speaks for it there can change before it's connected again.
    pub async fn let_go_to_seed(&self, id: &SessionId) -> Result<(), ApiError> {
        let Some(chat) = self.sessions.resident(id) else { return Ok(()) };
        Ok(chat.let_go().await?)
    }

    /// Connects the chat to its workspace's worker. Returns once the hub has all the worker has said of it.
    pub async fn connect_seeded_chat(self: &Arc<Self>, id: &SessionId) -> Result<(), ApiError> {
        let workspace = self.store.get_session(id)?.session.workspace_id;
        self.ensure_worker(&workspace).await?.attach(id).await;
        let mut view = self.scheduled_session(id).await?.view();
        let _caught_up = view.wait_for(|view| !view.stale).await;
        Ok(())
    }

    /// Has `sessions` speak for the chat over `link`, whatever that worker's own sessions would say.
    pub async fn speak_for_chat(
        self: &Arc<Self>,
        id: &SessionId,
        link: &WorkerLinkV7,
        sessions: SessionsClient,
    ) -> Result<SessionHandle, ApiError> {
        let chat = self.scheduled_session(id).await?;
        chat.let_go().await?;
        let _lost = chat.connect_on(link.id(), sessions).await?;
        Ok(chat)
    }

    /// Writes the event at `seq` with the time and body given. It tells clients nothing, since no event changes once
    /// it's recorded, so it's for a chat no client follows yet.
    pub async fn seed_event_update(
        &self,
        session: &SessionId,
        seq: Seq,
        ts_ms: i64,
        body: &EventBody,
    ) -> Result<(), ApiError> {
        let (id, body) = (session.clone(), body.clone());
        self.blocking(move |store| store.seed_update_event(&id, seq, ts_ms, &body)).await?;
        Ok(())
    }

    /// Has the person last done something in the workspace at `at_ms`.
    pub async fn seed_activity(&self, workspace: &WorkspaceId, at_ms: Option<i64>) -> Result<(), ApiError> {
        let id = workspace.clone();
        self.blocking(move |store| store.seed_activity(&[(&id, at_ms)], &[])).await?;
        self.announce_workspace(workspace).await;
        Ok(())
    }

    /// Keeps how a reply was heard as a device that has the conversation, or the hub, would, whether or not the mode is
    /// on.
    pub async fn seed_reply_heard(
        &self,
        id: &SessionId,
        message: &MessageId,
        ending: Ending,
        by: SettledBy,
    ) -> Result<(), ApiError> {
        let (id, message) = (id.clone(), message.clone());
        if let Some(heard) = self.blocking(move |store| store.keep_reply_heard(&id, &message, ending, by)).await? {
            self.notify(HubNotice::ReplyHeard(heard));
        }
        Ok(())
    }

    /// Starts the wait as an agent's asking for it does, with what it was given as its first read.
    pub async fn seed_wait(&self, wait: Follow) -> Result<Follow, ApiError> {
        let started = self.blocking(move |store| store.start_follow(&wait).map(|kept| (wait, kept))).await?;
        let (wait, kept) = started;
        self.keep_wait_read(&wait).await;
        self.work_changed();
        self.announce_chat_of(&wait).await;
        Ok(self.as_read(kept))
    }

    pub async fn seed_subagent(&self, subagent: &Subagent) -> Result<Subagent, ApiError> {
        let writing = subagent.clone();
        let stored = self.blocking(move |store| store.seed_subagent(&writing)).await?;
        self.announce_subagents(stored.session_id.clone(), vec![stored.id.clone()]).await?;
        Ok(stored)
    }

    /// Shows what `tail` says the chat's agent is writing. The device with the conversation reads out what it says is
    /// being read, until `closed`.
    pub async fn seed_tail(
        self: &Arc<Self>,
        id: &SessionId,
        mut tail: Tail,
        closed: watch::Receiver<bool>,
    ) -> Result<(), ApiError> {
        let chat = self.scheduled_session(id).await?;
        if let Some(through) = tail.speaking.take() {
            let device = self.store.get_session(id)?.session.interaction.device().cloned();
            self.session_speaking(id.clone(), device, closed, through).await?;
        }
        let run = self.store.recorded_execution(id)?.and_then(|execution| execution.run).map(|run| run.id);
        let Tail { messages, retrying, covering, .. } = tail;
        let covering = covering.map(|covering| *covering);
        chat.transcript().replace(LiveOutput { run, messages, retrying, covering });
        Ok(())
    }

    /// Appends the event and shows it to whoever reads the chat.
    pub async fn seed_live_event(
        self: &Arc<Self>,
        session_id: &SessionId,
        ts_ms: i64,
        body: EventBody,
    ) -> Result<SessionEvent, ApiError> {
        let (id, chat) = (session_id.clone(), self.scheduled_session(session_id).await?);
        let event = chat.change(move |store, chat| {
            let seq = store.seed_event(chat, ts_ms, &body)?;
            store
                .read_events(&id, seq, 1, u64::MAX, false)?
                .pop()
                .ok_or_else(|| StoreError::NotFound { kind: "event", id: seq.to_string() })
        });
        Ok(event.await?)
    }
}
