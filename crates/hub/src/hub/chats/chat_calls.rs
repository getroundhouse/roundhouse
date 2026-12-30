use std::sync::Arc;

use protocol::client::ApiError;
use protocol::model::{ChatId, StoppedBy, SubagentId};
use tokio::sync::Notify;

use super::super::{ChatKey, Hub};
use crate::hub::follows::FollowUps;
use crate::scheduling::SubmitError;
use crate::store::{Fact, View};

#[derive(Default)]
pub(in super::super) struct Registry {
    pub(super) transcripts: std::collections::HashMap<ChatId, std::sync::Weak<crate::chat::Transcript>>,
    pub(super) scheduled: super::scheduled::Schedules,
    pub(super) workspaces: super::scheduled::Workspaces,
    pub(super) finishing: bool,
    /// Told whenever a chat opens.
    pub(super) opened: Arc<Notify>,
    pub(in crate::hub) follow_ups: FollowUps,
}

impl Registry {
    pub(in crate::hub) fn forget(&mut self, id: &ChatId) {
        if let Some(transcript) = self.transcripts.remove(id).and_then(|entry| entry.upgrade()) {
            transcript.deleted();
        }
        if let Some(slot) = self.scheduled.remove(id)
            && let Some(Some(running)) = slot.get()
        {
            running.finish();
        }
    }
}

impl Hub {
    pub(crate) async fn transcript(&self, id: &ChatId) -> Result<Arc<crate::chat::Transcript>, SubmitError> {
        self.schedulers.transcript(&self.store, id).await
    }

    /// Deleting an unused chat never allocates an owner. For a used chat Stop may outlive the close.
    pub(crate) async fn close_chat(self: &Arc<Self>, id: ChatId, force: bool) -> Result<(), ApiError> {
        let key = id.clone();
        let deleted = self.committing(move |store| store.delete_unused_chat(&key)).await?;
        let Some((chat, _rev, told)) = deleted else {
            let chat = self.scheduler(&id).await?;
            let closed = if force { chat.close_anyway().await } else { chat.close().await };
            closed?;
            return self.announce_questions(id).await;
        };
        self.schedulers.lock().forget(&id);
        self.after_judging(told).await;
        let key = crate::hub::ChatKey { workspace_id: chat.workspace_id, chat_id: id.clone() };
        self.chat_observations_gone(&key).await;
        self.remove_chat_files(&id).await;
        Ok(())
    }

    /// Reopening leaves delivery stopped until a new prompt resumes it.
    pub(crate) async fn reopen_chat(self: &Arc<Self>, id: ChatId) -> Result<(), ApiError> {
        self.scheduler(&id).await?.reopen().await?;
        Ok(())
    }

    pub(crate) async fn recorded_subagent(
        &self,
        id: ChatId,
        named: SubagentId,
    ) -> Result<Option<SubagentId>, ApiError> {
        self.blocking(move |store| store.recorded_subagent(&id, &named)).await
    }

    pub(crate) fn chat_changed(&self, chat: &ChatKey, facts: &[Fact]) {
        self.store.chat_changed(&chat.chat_id, &chat.workspace_id, facts);
    }

    pub(crate) fn watch(&self, view: View) -> tokio::sync::watch::Receiver<()> {
        self.store.watch(view)
    }

    pub(crate) fn delivery_memory(&self, id: &ChatId) -> hub_scheduling::InMemory {
        self.schedulers.scheduling_facts(id).map_or_default(|(memory, _, _)| memory)
    }

    /// Returns once saved, which can be before the chat's work ends.
    pub(crate) async fn stop_chat(self: &Arc<Self>, id: ChatId, by: StoppedBy) -> Result<(), SubmitError> {
        self.scheduler(&id).await?.stop(by).await
    }
}
