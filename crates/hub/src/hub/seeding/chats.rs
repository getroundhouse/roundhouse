//! Chats and what's in them, with the times a test chooses, told of as the hub tells of each.

use std::sync::Arc;

use protocol::client::{ApiError, HubNotice};
use protocol::event::{ChatEvent, EventBody};
use protocol::model::{ChatId, Ending, Follow, MessageId, Seq, SettledBy, Subagent, WorkspaceId};
use protocol::tail::Tail;
use protocol::worker::executions::{ExecutionsClient, LiveOutput};
use tokio::sync::watch;

use super::super::{Hub, WorkerLinkV8};
use crate::scheduling::SchedulerHandle;
use crate::store::StoreError;

impl Hub {
    pub async fn seed_chat_change(
        self: &Arc<Self>,
        id: &ChatId,
        change: crate::store::ChatSeed,
    ) -> Result<(), ApiError> {
        let chat = self.scheduler(id).await?;
        chat.change(move |store, chat| store.seed_change(chat, change)).await?;
        Ok(())
    }

    /// A test can replace the scripted agent with reports it publishes itself.
    pub async fn connect_seeded_chat(
        self: &Arc<Self>,
        id: &ChatId,
        replace: bool,
    ) -> Result<SchedulerHandle, ApiError> {
        let chat = self.scheduler(id).await?;
        if replace {
            chat.let_go().await?;
        }
        self.connect_to_worker(id, true).await?;
        Ok(chat)
    }

    /// Has `executions` speak for the chat over `link`, whatever that worker's own executions would say.
    pub async fn speak_for_chat(
        self: &Arc<Self>,
        id: &ChatId,
        link: &WorkerLinkV8,
        executions: ExecutionsClient,
    ) -> Result<SchedulerHandle, ApiError> {
        let chat = self.scheduler(id).await?;
        chat.let_go().await?;
        let _lost = chat.connect_worker(link, executions).await?;
        Ok(chat)
    }

    /// Writes the event at `seq` with the time and body given. It tells clients nothing, since no event changes once
    /// it's recorded, so it's for a chat no client follows yet.
    pub async fn seed_event_update(
        &self,
        chat: &ChatId,
        seq: Seq,
        ts_ms: i64,
        body: &EventBody,
    ) -> Result<(), ApiError> {
        let (id, body) = (chat.clone(), body.clone());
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
        id: &ChatId,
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
        Ok(self.as_read(kept))
    }

    pub async fn seed_subagent(&self, subagent: &Subagent) -> Result<Subagent, ApiError> {
        let writing = subagent.clone();
        let stored = self.blocking(move |store| store.seed_subagent(&writing)).await?;
        self.announce_subagents(stored.chat_id.clone(), vec![stored.id.clone()]).await?;
        Ok(stored)
    }

    /// Shows what `tail` says the chat's agent is writing. The device with the conversation reads out what it says is
    /// being read, until `closed`.
    pub async fn seed_tail(
        self: &Arc<Self>,
        id: &ChatId,
        mut tail: Tail,
        closed: watch::Receiver<bool>,
    ) -> Result<(), ApiError> {
        let chat = self.scheduler(id).await?;
        if let Some(through) = tail.speaking.take() {
            chat.change(move |store, schedule| {
                let device = schedule.read(store)?.interaction.device().cloned();
                store.read_out(schedule, device.as_ref(), through, closed)
            })
            .await?;
        }
        let run = self.store.recorded_execution(id)?.and_then(|execution| execution.run).map(|run| run.id);
        let Tail { messages, retrying, covering, .. } = tail;
        let covering = covering.map(|covering| *covering);
        self.transcript(id).await?.replace(LiveOutput { run, messages, retrying, covering });
        Ok(())
    }

    /// Appends the event and shows it to whoever reads the chat.
    pub async fn seed_live_event(
        self: &Arc<Self>,
        chat_id: &ChatId,
        ts_ms: i64,
        body: EventBody,
    ) -> Result<ChatEvent, ApiError> {
        let (id, chat) = (chat_id.clone(), self.scheduler(chat_id).await?);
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
