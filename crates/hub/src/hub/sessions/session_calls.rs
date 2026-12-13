use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use protocol::capability::approvals::Decision;
use protocol::capability::settings::Settings;
use protocol::capability::setup::ServerName;
use protocol::client::agent::PromptSent;
use protocol::client::listed::SessionRecords;
use protocol::client::log::ReadLimit;
use protocol::client::{ApiError, ErrorCode, HubNotice, log};
use protocol::event::SessionEvent;
use protocol::find::{Found, Needle};
use protocol::model::{
    ApprovalId, AttachmentId, ClientDevice, ClientMessageId, CompactionLine, DecisionDraft, DraftToKeep, Ending, Level,
    MessageId, Place, PromptLine, RecordKey, RunId, Seq, Session, SessionId, SpokenThrough, SubagentId, WorkspaceId,
};
use protocol::prompt::Prompt;
use tokio::sync::oneshot;
use tracing::warn;

use super::super::Hub;
use crate::error::internal;
use crate::hub::SessionKey;
use crate::session::{Command, LiveSession, ReadingOn, Unready};
use crate::store::{Places, Reading, Store, StoreError};

#[derive(Default)]
pub(in super::super) struct Sessions {
    pub(in super::super) live: HashMap<SessionId, Arc<LiveSession>>,
    /// The sessions deleted, so one read from the store just before it was deleted isn't brought back once it's gone.
    pub(super) deleted: HashSet<SessionId>,
}

impl Sessions {
    /// Returns the session's live copy, starting one with `start` if there's none, or an error if the session has been
    /// deleted.
    pub(in super::super) fn keep(
        &mut self,
        id: &SessionId,
        start: impl FnOnce() -> Arc<LiveSession>,
    ) -> Result<Arc<LiveSession>, ApiError> {
        if self.deleted.contains(id) {
            return Err(StoreError::NotFound { kind: "session", id: id.to_string() }.into());
        }
        Ok(self.live.entry(id.clone()).or_insert_with(start).clone())
    }

    pub(super) fn forget(&mut self, id: &SessionId) -> Option<Arc<LiveSession>> {
        self.deleted.insert(id.clone());
        self.live.remove(id)
    }
}

impl Hub {
    pub(crate) async fn session_list(&self, workspace_id: WorkspaceId) -> Result<Vec<Session>, ApiError> {
        self.blocking(move |store| store.list_sessions(&workspace_id)).await
    }

    pub(crate) async fn session_get(&self, id: SessionId) -> Result<Session, ApiError> {
        self.blocking(move |store| store.get_session(&id).map(|stored| stored.session)).await
    }

    pub(crate) async fn session_read(
        &self,
        id: SessionId,
        from_seq: Seq,
        limit: u32,
        max_bytes: Option<u64>,
        include_raw: bool,
    ) -> Result<log::Events, ApiError> {
        let read = ReadLimit::asked(limit, max_bytes);
        self.blocking(move |store| {
            let last_seq = store.get_session(&id)?.session.last_seq;
            let events = store.read_events(&id, from_seq, read.events, read.bytes, include_raw)?;
            Ok(log::Events { events, last_seq })
        })
        .await
    }

    pub(crate) async fn session_prompt_list(&self, id: SessionId) -> Result<Vec<PromptLine>, ApiError> {
        self.blocking(move |store| {
            store.get_session(&id)?;
            store.prompt_lines(&id)
        })
        .await
    }

    pub(crate) async fn session_compaction_list(&self, id: SessionId) -> Result<Vec<CompactionLine>, ApiError> {
        self.blocking(move |store| {
            store.get_session(&id)?;
            store.compaction_lines(&id)
        })
        .await
    }

    pub(crate) async fn session_find(
        &self,
        id: SessionId,
        subagent: Option<SubagentId>,
        query: &str,
    ) -> Result<Found, ApiError> {
        let needle = Needle::new(query).map_err(|e| ApiError::new(ErrorCode::InvalidRequest, e.to_string()))?;
        self.blocking(move |store| {
            store.get_session(&id)?;
            let subagent = subagent.map(|named| store.subagent_named(&id, &named)).transpose()?;
            store.find_events(&id, subagent.as_ref(), &needle)
        })
        .await
    }

    pub(crate) async fn recorded_subagent(
        &self,
        id: SessionId,
        named: SubagentId,
    ) -> Result<Option<SubagentId>, ApiError> {
        self.blocking(move |store| store.recorded_subagent(&id, &named)).await
    }

    /// Reads for a subscriber, never past `through`.
    pub(crate) async fn read_page(
        &self,
        id: SessionId,
        from_seq: Seq,
        through: Seq,
    ) -> Result<Vec<SessionEvent>, ApiError> {
        let limit = u32::try_from(through.get() - from_seq.get() + 1)
            .map_or(crate::server::PUMP_PAGE_EVENTS, |n| n.min(crate::server::PUMP_PAGE_EVENTS));
        self.blocking(move |store| store.read_events(&id, from_seq, limit, ReadLimit::BYTES, false)).await
    }

    pub(crate) async fn session_read_places(
        &self,
        id: SessionId,
        subagent: Option<SubagentId>,
        from_place: Place,
        limit: u32,
        max_bytes: Option<u64>,
        include_raw: bool,
    ) -> Result<log::PlacedEvents, ApiError> {
        let read = ReadLimit::asked(limit, max_bytes);
        self.blocking(move |store| {
            store.get_session(&id)?;
            let subagent = subagent.map(|named| store.subagent_named(&id, &named)).transpose()?;
            let places = Places { subagent: subagent.as_ref(), from: from_place, through: None };
            let (events, last_place) = store.read_places(&id, places, read.events, read.bytes, include_raw)?;
            Ok(log::PlacedEvents { events, last_place })
        })
        .await
    }

    /// Never past `through`.
    pub(crate) async fn read_places_page(
        &self,
        id: SessionId,
        subagent: Option<SubagentId>,
        from: Place,
        through: Seq,
    ) -> Result<Vec<SessionEvent>, ApiError> {
        self.blocking(move |store| {
            let places = Places { subagent: subagent.as_ref(), from, through: Some(through) };
            let limit = crate::server::PUMP_PAGE_EVENTS;
            Ok(store.read_places(&id, places, limit, ReadLimit::BYTES, false)?.0)
        })
        .await
    }

    /// Read under the lock a change to one takes, so the list's revision takes in none it lacks.
    pub(crate) async fn session_records(&self, id: SessionId) -> Result<SessionRecords, ApiError> {
        let level = Level::Session { id: id.clone() };
        let list = self.blocking(move |store| {
            store.get_session(&id)?;
            store.list_session_records(&id)
        });
        let (records, observations) = self.observations.listed_with(&level, list).await;
        Ok(SessionRecords { observations, ..records? })
    }

    /// Goes at client protocol 8: clients of protocol 6 from before `session_send` send it.
    pub(crate) async fn session_prompt(
        self: &Arc<Self>,
        id: SessionId,
        client_msg_id: Option<ClientMessageId>,
        prompt: Prompt<AttachmentId>,
        device: Option<ClientDevice>,
    ) -> Result<(Seq, bool), ApiError> {
        let sent = self.session_send(id, client_msg_id, prompt, device, Unready::AsAPrompt).await?;
        let PromptSent::Recorded { seq, duplicate } = sent else {
            return Err(internal("a prompt sent with session_prompt wasn't recorded"));
        };
        Ok((seq, duplicate))
    }

    pub(crate) async fn session_send(
        self: &Arc<Self>,
        id: SessionId,
        client_msg_id: Option<ClientMessageId>,
        prompt: Prompt<AttachmentId>,
        device: Option<ClientDevice>,
        unready: Unready,
    ) -> Result<PromptSent, ApiError> {
        prompt.check()?;
        let session = self.live_session(&id).await?;
        let (reply, sent) = oneshot::channel();
        session
            .command(Command::Prompt {
                operation: crate::store::operations::Operation::current(),
                client_msg_id,
                prompt,
                device,
                unready,
                reply,
            })
            .await?;
        sent.await.map_err(|_| internal("the session has stopped"))?
    }

    pub(crate) async fn session_decide(
        self: &Arc<Self>,
        id: SessionId,
        approval_id: ApprovalId,
        decision: Decision,
    ) -> Result<(), ApiError> {
        let session = self.live_session(&id).await?;
        let (reply, done) = oneshot::channel();
        session.command(Command::Decide { approval_id, decision, reply }).await?;
        done.await.map_err(|_| internal("the session has stopped"))?
    }

    pub(crate) async fn session_configure(
        self: &Arc<Self>,
        id: SessionId,
        change: Settings,
    ) -> Result<Session, ApiError> {
        crate::session::ChatSettings::keeps(&change)?;
        let session = self.live_session(&id).await?;
        // Not through the session's queue, because a prompt waiting on setup holds that. The choice
        // has to apply when that prompt finally starts the agent.
        session.configure(change).await
    }

    /// A chat nothing has been sent in has nothing to go back to, so closing it deletes it, before anything else, so
    /// nothing of it is brought into memory only to be let go.
    pub(crate) async fn session_close(self: &Arc<Self>, id: SessionId) -> Result<Session, ApiError> {
        let owned = id.clone();
        let Some((was, rev, told)) = self.committing(move |store| store.delete_unused_session(&owned)).await? else {
            return self.live_session(&id).await?.close().await;
        };
        let forgotten = self.sessions.lock().forget(&id);
        self.notify(HubNotice::Removed { record: RecordKey::Session { id: id.clone() }, rev });
        self.after_judging(told).await;
        if let Some(session) = forgotten {
            session.end().await;
        }
        // After its agent's end, so nothing it said after is kept.
        self.session_observations_gone(&SessionKey { workspace_id: was.workspace_id.clone(), session_id: id.clone() })
            .await;
        // Gone whether or not its files are, so failing only leaves them on disk.
        if let Err(e) = self.attachment_files.remove_session(&id).await {
            warn!(name: "session.files_unremoved", session_id = %id, error = %e, "Couldn't remove a session's files");
        }
        Ok(was)
    }

    pub(crate) async fn session_reopen(self: &Arc<Self>, id: SessionId) -> Result<Session, ApiError> {
        self.live_session(&id).await?.reopen().await
    }

    pub(crate) async fn session_conversation_start(
        self: &Arc<Self>,
        id: SessionId,
        device: ClientDevice,
    ) -> Result<Session, ApiError> {
        self.live_session(&id).await?.start_conversation(device).await
    }

    pub(crate) async fn session_conversation_end(self: &Arc<Self>, id: SessionId) -> Result<Session, ApiError> {
        self.live_session(&id).await?.end_conversation().await
    }

    pub(crate) async fn session_reply_heard(
        self: &Arc<Self>,
        id: SessionId,
        device: Option<&ClientDevice>,
        message: MessageId,
        ending: Ending,
    ) -> Result<(), ApiError> {
        self.live_session(&id).await?.keep_reply_heard(device, message, ending).await
    }

    pub(crate) async fn session_speaking(
        self: &Arc<Self>,
        id: SessionId,
        device: Option<&ClientDevice>,
        on: ReadingOn,
        through: SpokenThrough,
    ) -> Result<(), ApiError> {
        self.live_session(&id).await?.speaking(device, on, through).await
    }

    pub(crate) async fn session_mark_read(&self, id: SessionId, through_seq: Seq) -> Result<Session, ApiError> {
        self.change_session(move |store| store.mark_read(&id, through_seq)).await
    }

    pub(crate) async fn session_mark_unread(&self, id: SessionId) -> Result<Session, ApiError> {
        self.change_session(move |store| store.mark_unread(&id)).await
    }

    /// Keeps the chat's draft, unless what's there was typed after it.
    pub(crate) async fn session_draft(
        &self,
        id: SessionId,
        draft: DraftToKeep,
        typed_at_ms: Option<i64>,
    ) -> Result<Session, ApiError> {
        self.change_session(move |store| store.set_draft(&id, &draft, typed_at_ms)).await
    }

    pub(crate) async fn session_decision_draft(
        &self,
        id: SessionId,
        draft: Option<DecisionDraft>,
    ) -> Result<Session, ApiError> {
        self.change_session(move |store| store.set_decision_draft(&id, draft.as_ref())).await
    }

    /// Only the store's lock orders this against an agent's events, so this can announce its copy after a newer one of
    /// theirs, which the feed then leaves out.
    pub(super) async fn change_session(
        &self,
        change: impl FnOnce(&Store) -> Result<Reading, StoreError> + Send + 'static,
    ) -> Result<Session, ApiError> {
        let Reading { session, changed } = self.committing(change).await?;
        if changed {
            self.notify(HubNotice::Session(session.session.clone()));
        }
        Ok(session.session)
    }

    pub(crate) async fn session_compact(
        self: &Arc<Self>,
        id: SessionId,
        client_msg_id: Option<ClientMessageId>,
        keeping: Option<String>,
    ) -> Result<(), ApiError> {
        let session = self.live_session(&id).await?;
        self.compacts(session.agent())?;
        let (reply, done) = oneshot::channel();
        session
            .command(Command::Compact {
                operation: crate::store::operations::Operation::current(),
                client_msg_id,
                keeping,
                reply,
            })
            .await?;
        done.await.map_err(|_| internal("the session has stopped"))?
    }

    pub(crate) async fn session_goal(
        self: &Arc<Self>,
        id: SessionId,
        change: protocol::client::agent::GoalChange,
    ) -> Result<(), ApiError> {
        let session = self.live_session(&id).await?;
        let (reply, done) = oneshot::channel();
        let stopped = session.stops.subscribe();
        session.command(Command::Goal { change, reply, stopped }).await?;
        done.await.map_err(|_| internal("the session has stopped"))?
    }

    pub(crate) async fn session_reload_tool_server(
        self: &Arc<Self>,
        id: SessionId,
        server: ServerName,
    ) -> Result<(), ApiError> {
        let session = self.live_session(&id).await?;
        let (reply, done) = oneshot::channel();
        session.command(Command::ReloadToolServer { server, reply }).await?;
        done.await.map_err(|_| internal("the session has stopped"))?
    }

    pub(crate) async fn session_restart_agent(
        self: &Arc<Self>,
        id: SessionId,
        run: RunId,
        force: bool,
    ) -> Result<Session, ApiError> {
        self.live_session(&id).await?.restart_agent(run, force).await
    }

    pub(crate) async fn session_cancel(self: &Arc<Self>, id: SessionId) -> Result<(), ApiError> {
        let session = self.live_session(&id).await?;
        // Withdraw pending goals before cancelling setup can release them.
        session.stops.send_replace(());
        self.cancel_setup(&session.workspace_id);
        let (reply, done) = oneshot::channel();
        session.command(Command::Cancel { reply }).await?;
        done.await.map_err(|_| internal("the session has stopped"))?
    }
}
