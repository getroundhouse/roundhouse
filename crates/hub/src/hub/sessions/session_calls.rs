use std::collections::HashSet;
use std::sync::Arc;

use protocol::capability::approvals::Decision;
use protocol::capability::settings::Settings;
use protocol::capability::setup::ServerName;
use protocol::client::listed::SessionRecords;
use protocol::client::log::ReadLimit;
use protocol::client::{ApiError, HubNotice, log};
use protocol::event::SessionEvent;
use protocol::model::{
    ApprovalId, DecisionDraft, DraftToKeep, Level, RecordKey, Seq, Session, SessionId, StoppedBy, SubagentId,
};
use tokio::sync::Notify;

use super::super::Hub;
use crate::hub::SessionKey;
use crate::hub::follows::FollowUps;
use crate::scheduling::SubmitError;
use crate::store::{Reading, Store, StoreError};

#[derive(Default)]
pub(in super::super) struct Sessions {
    pub(super) scheduled: super::scheduled::Schedules,
    pub(super) workspaces: super::scheduled::Workspaces,
    pub(super) finishing: bool,
    /// Told whenever a chat opens.
    pub(super) opened: Arc<Notify>,
    pub(in crate::hub) follow_ups: FollowUps,
    /// The sessions deleted, so one read from the store just before it was deleted isn't brought back once it's gone.
    pub(super) deleted: HashSet<SessionId>,
}

impl Sessions {
    pub(in crate::hub) fn forget(&mut self, id: &SessionId) {
        self.deleted.insert(id.clone());
        if let Some(slot) = self.scheduled.remove(id)
            && let Some(Some(running)) = slot.get()
        {
            running.finish();
        }
    }
}

impl Hub {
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

    pub(crate) async fn session_decide(
        self: &Arc<Self>,
        id: SessionId,
        approval_id: ApprovalId,
        decision: Decision,
    ) -> Result<(), ApiError> {
        Ok(self.scheduled_session(&id).await?.decide(approval_id, decision).await?)
    }

    pub(crate) async fn session_configure(
        self: &Arc<Self>,
        id: SessionId,
        change: Settings,
    ) -> Result<Session, ApiError> {
        let chat = self.scheduled_session(&id).await?;
        self.configure_chat(&chat, change, None).await
    }

    /// A chat nothing has been sent in has nothing to go back to, so closing it deletes it. A used one closes as soon
    /// as it's saved, and its agent can still be stopping then.
    pub(crate) async fn session_close(self: &Arc<Self>, id: SessionId) -> Result<Session, ApiError> {
        let owned = id.clone();
        let Some((was, rev, told)) = self.committing(move |store| store.delete_unused_session(&owned)).await? else {
            self.scheduled_session(&id).await?.close().await?;
            self.announce_questions(id.clone()).await?;
            return self.session_get(id).await;
        };
        self.sessions.lock().forget(&id);
        self.notify(HubNotice::Removed { record: RecordKey::Session { id: id.clone() }, rev });
        self.after_judging(told).await;
        self.session_observations_gone(&SessionKey { workspace_id: was.workspace_id.clone(), session_id: id.clone() })
            .await;
        // Gone whether or not its files are, so failing only leaves them on disk.
        self.remove_session_files(&id).await;
        Ok(was)
    }

    /// Whatever stopped it is still in force. Only a new prompt has it go on.
    pub(crate) async fn session_reopen(self: &Arc<Self>, id: SessionId) -> Result<Session, ApiError> {
        self.scheduled_session(&id).await?.reopen().await?;
        self.session_get(id).await
    }

    /// Returns once saved, which can be before the chat's work ends.
    pub(crate) async fn stop_chat(self: &Arc<Self>, id: SessionId, by: StoppedBy) -> Result<(), SubmitError> {
        self.scheduled_session(&id).await?.stop(by).await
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
    pub(in crate::hub) async fn change_session(
        &self,
        change: impl FnOnce(&Store) -> Result<Reading, StoreError> + Send + 'static,
    ) -> Result<Session, ApiError> {
        let Reading { session, changed } = self.committing(change).await?;
        if changed {
            self.notify(HubNotice::Session(session.session.clone()));
        }
        Ok(session.session)
    }

    pub(crate) async fn session_goal(
        self: &Arc<Self>,
        id: SessionId,
        change: protocol::client::agent::GoalChange,
    ) -> Result<(), ApiError> {
        Ok(self.scheduled_session(&id).await?.change_goal(change).await?)
    }

    pub(crate) async fn session_reload_tool_server(
        self: &Arc<Self>,
        id: SessionId,
        server: ServerName,
    ) -> Result<(), ApiError> {
        let chat = self.scheduled_session(&id).await?;
        self.reload_tool_server(&chat, &server).await
    }
}
