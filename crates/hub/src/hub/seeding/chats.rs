//! Chats and what's in them, with the times a test chooses, told of as the hub tells of each.

use std::sync::Arc;

use protocol::client::ApiError;
use protocol::event::{EventBody, SessionEvent};
use protocol::model::{
    Ending, Follow, MessageId, RunId, Seq, Session, SessionId, SessionStatus, SettledBy, Subagent, WorkspaceId,
};
use protocol::tail::Tail;

use super::super::Hub;
use crate::session::{CarriedOver, LiveSession, Starting};
use crate::store::{StoreError, StoredSession};

impl Hub {
    /// Makes the chat with `events` in it at the times given, and its workspace last worked in at
    /// `workspace_active_at_ms`. The chat's own activity is as its record says, whatever its events would note. One
    /// that isn't idle is live, as a chat a hub carries on with is.
    pub async fn seed_chat(
        self: &Arc<Self>,
        stored: &StoredSession,
        events: &[(i64, EventBody)],
        workspace_active_at_ms: Option<i64>,
    ) -> Result<Vec<SessionEvent>, ApiError> {
        let (writing, events) = (stored.clone(), events.to_vec());
        let (seeded, made) = self
            .blocking(move |store| {
                let session = &writing.session;
                store.insert_session(&writing, None)?;
                let seeded = if events.is_empty() { Vec::new() } else { store.seed_events(&session.id, &events)? };
                let workspaces = [(&session.workspace_id, workspace_active_at_ms)];
                store.seed_activity(&workspaces, &[(&session.id, session.user_active_at_ms)])?;
                Ok((seeded, store.get_session(&session.id)?.session))
            })
            .await?;
        if made.status != SessionStatus::Idle {
            self.seed_session_live(&made.id, None, None).await?;
        }
        self.told_of_chat_made(made).await;
        Ok(seeded)
    }

    /// Writes every column of the chat's record as it's given. One made `live` carries on, before clients are told,
    /// with the agent its record says runs.
    pub async fn seed_session_update(self: &Arc<Self>, session: &Session, live: bool) -> Result<Session, ApiError> {
        let writing = session.clone();
        self.blocking(move |store| store.seed_update_session(&writing)).await?;
        if live {
            let run = session.agent_capabilities.as_ref().map(|capabilities| capabilities.run);
            self.seed_session_live(&session.id, run, None).await?;
        }
        self.announce_session(session.id.clone()).await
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

    /// Keeps how a reply was heard as a device that has the conversation, or the hub, would, whether or not the chat is
    /// live.
    pub async fn seed_reply_heard(
        &self,
        id: &SessionId,
        message: &MessageId,
        ending: Ending,
        by: SettledBy,
    ) -> Result<(), ApiError> {
        self.reply_heard_kept(id.clone(), message.clone(), ending, by).await
    }

    /// Starts the wait as an agent's asking for it does, with what it was given as its first read.
    pub async fn seed_wait(&self, wait: Follow) -> Result<Follow, ApiError> {
        self.start_follow_told(wait).await
    }

    pub async fn seed_subagent(&self, subagent: &Subagent) -> Result<Subagent, ApiError> {
        let writing = subagent.clone();
        let stored = self.blocking(move |store| store.seed_subagent(&writing)).await?;
        self.announce_subagents(stored.session_id.clone(), vec![stored.id.clone()]).await?;
        Ok(stored)
    }

    /// Loads (or refreshes) `session_id` in the hub's live session table from `Store`, optionally carrying over an
    /// active agent run on the workspace's worker and seeding an in-progress [`Tail`].
    pub async fn seed_session_live(
        self: &Arc<Self>,
        session_id: &SessionId,
        run: Option<RunId>,
        tail: Option<Tail>,
    ) -> Result<(), ApiError> {
        let owned = session_id.clone();
        let starting = self.blocking(move |store| Starting::read(store, &owned)).await?;
        let carried = match run {
            Some(run) => {
                let link = self.ensure_worker(&starting.stored.session.workspace_id).await?;
                Some(CarriedOver { link: link.id, run, recorded: None, untaken: Vec::new() })
            }
            None => None,
        };
        self.seed_on_link(starting, carried, tail)
    }

    /// Whether the Worker 7 table still tracks a generation or waiting link for `instance`.
    pub fn worker_v7_tracked(&self, instance: &protocol::model::InstanceId) -> bool {
        self.worker_v7.generations.lock().contains_key(instance) || self.worker_v7.waiting.lock().contains_key(instance)
    }

    /// Supplies just the live run for a permission check. No inventory or input is delivered on this link.
    pub async fn seed_worker_v7_run(
        self: &Arc<Self>,
        session_id: &SessionId,
        link: &crate::WorkerLinkV7,
        run: RunId,
    ) -> Result<(), ApiError> {
        let id = session_id.clone();
        let starting = self.blocking(move |store| Starting::read(store, &id)).await?;
        let carried = CarriedOver { link: link.id(), run, recorded: None, untaken: Vec::new() };
        self.seed_on_link(starting, Some(carried), None)
    }

    fn seed_on_link(
        self: &Arc<Self>,
        starting: Starting,
        carried: Option<CarriedOver>,
        tail: Option<Tail>,
    ) -> Result<(), ApiError> {
        let id = starting.stored.session.id.clone();
        let mut sessions = self.sessions.lock();
        sessions.live.remove(&id);
        sessions.keep(&id, || LiveSession::seed_started(self, starting, carried, tail))?;
        Ok(())
    }

    /// Appends a single event into `Store` and notifies live session subscribers so the pump sends it out.
    pub async fn seed_live_event(
        self: &Arc<Self>,
        session_id: &SessionId,
        ts_ms: i64,
        body: EventBody,
    ) -> Result<SessionEvent, ApiError> {
        let owned = session_id.clone();
        let event = self
            .blocking(move |store| {
                let mut recorded = store.seed_events(&owned, &[(ts_ms, body)])?;
                recorded.pop().ok_or_else(|| StoreError::NotFound { kind: "event", id: owned.to_string() })
            })
            .await?;
        if let Some(live) = self.sessions.lock().live.get(session_id).cloned() {
            live.note_seeded_event(event.seq, event.subagent.clone());
        }
        Ok(event)
    }
}
