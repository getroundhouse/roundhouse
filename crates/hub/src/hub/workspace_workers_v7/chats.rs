//! Which chats use a workspace's link, and what becomes of them once its worker has gone.

use std::future::pending;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use protocol::client::ApiError;
use protocol::model::{ChatId, Workspace, WorkspaceId};
use tokio::task::JoinSet;
use tracing::{Instrument as _, warn};

use crate::hub::{Hub, WorkerLinkV7};
use crate::scheduling::Lost;
use crate::worker_link::WorkerLinkId;

impl Hub {
    /// Hold the link first so a chat that opens meanwhile can find it.
    pub(crate) fn chats_taken_up(self: &Arc<Self>, workspace: &Workspace, link: &Arc<WorkerLinkV7>) {
        let (hub, id, link) = (self.clone(), workspace.id.clone(), link.clone());
        let connecting = async move {
            let mut connecting = JoinSet::new();
            for chat in hub.chats_to_follow(id).await {
                let link = link.clone();
                connecting.spawn(async move { link.attach(&chat).await }.in_current_span());
            }
            connecting.join_all().await;
        };
        tokio::spawn(connecting.in_current_span());
    }

    /// Reconcile work on disk and resident chats whose idle reports went stale.
    pub(super) async fn chats_to_follow(&self, id: WorkspaceId) -> Vec<ChatId> {
        let mut chats = self.unfinished_chats(Some(&id)).await;
        match self.blocking(move |store| store.chats_with_execution(&id)).await {
            Ok(previous) => chats.extend(previous.into_iter().filter(|id| self.schedulers.resident(id).is_some())),
            Err(error) => warn!(name:"workspace_worker.chats_unread",%error,"Couldn't list chats with worker reports"),
        }
        chats.sort_unstable();
        chats.dedup();
        chats
    }

    /// Only for a worker its provider says has gone, before another starts, since a lost connection doesn't show that
    /// its agents have ended.
    pub(crate) async fn chats_worker_gone(self: &Arc<Self>, workspace: &WorkspaceId) {
        for chat in self.unfinished_chats(Some(workspace)).await {
            let recorded = match self.scheduler(&chat).await {
                Ok(owner) => owner.worker_gone().await,
                Err(error) => Err(error),
            };
            if let Err(error) = recorded {
                warn!(name: "workspace_worker.loss_unrecorded", chat_id = %chat, %error, "Couldn't record that a chat's worker has gone");
            }
        }
    }

    /// Each then asks for a worker if it needs one, whether or not an earlier hub left any running.
    pub(crate) async fn open_unfinished_chats(self: Arc<Self>) {
        for chat in self.unfinished_chats(None).await {
            if let Err(error) = self.scheduler(&chat).await {
                warn!(name: "chat.unopened", chat_id = %chat, %error, "Couldn't open a chat with unfinished work");
            }
        }
    }

    /// Connects the chat to its workspace's worker, which is started if `start`. An earlier worker that may still be
    /// running is waited for, however long it takes. Fails only if there can be no worker for now.
    pub(crate) async fn connect_to_worker(self: &Arc<Self>, chat: &ChatId, start: bool) -> Result<(), ApiError> {
        // The chat asks as it opens. A link held from here on finds it open, and one held already is found here.
        let _open = self.scheduler(chat).await;
        let requested = chat.clone();
        let id = self.blocking(move |store| store.chat_workspace(&requested)).await?;
        let link = if start {
            loop {
                match self.ensure_worker_v7(&id).await {
                    Ok(link) => break Some(link),
                    Err(_) if self.shutting_down.load(Ordering::SeqCst) => return pending().await,
                    Err(_) if self.is_disconnected(&id) => self.until_worker_reachable(&id).await,
                    Err(e) => return Err(e),
                }
            }
        } else {
            self.worker_v7.held(&self.workspace(&id).await?.instance_id)
        };
        if let Some(link) = link {
            link.attach(chat).await;
        }
        Ok(())
    }

    pub(crate) fn held_link(&self, id: WorkerLinkId) -> Option<Arc<WorkerLinkV7>> {
        self.worker_v7.all_held().into_iter().find(|link| link.id() == id)
    }

    async fn unfinished_chats(&self, workspace: Option<&WorkspaceId>) -> Vec<ChatId> {
        let workspace = workspace.cloned();
        let chats = self.blocking(move |store| store.unfinished_chats(workspace.as_ref())).await;
        chats.unwrap_or_else(|e| {
            warn!(name: "chat.unfinished_unread", error = e.message, "Couldn't read which chats have unfinished work");
            Vec::new()
        })
    }
}

impl WorkerLinkV7 {
    /// Safe to repeat. A chat that's already on this link or a newer one stays there.
    pub(crate) async fn attach(self: &Arc<Self>, chat: &ChatId) {
        let lost = match self.connect_chat(chat).await {
            Ok((_, lost)) => lost,
            Err(error) => {
                return warn!(name: "chat.unattached", chat_id = %chat, %error, "Couldn't connect a chat to its worker");
            }
        };
        let (link, chat) = (Arc::downgrade(self), chat.clone());
        let watching = async move {
            let Ok(why) = lost.await else { return };
            let Some(link) = link.upgrade().filter(|link| link.connected().is_ok()) else { return };
            // A worker asked to stop closes the link once the hub has recorded its last reports.
            if matches!(why, Lost::Command(_)) && link.state().ending() {
                return;
            }
            warn!(name: "chat.detached", chat_id = %chat, error = %why, "A chat lost its worker's events");
            match why {
                // On this connection a command can still arrive after the worker says what it has. A new one settles
                // it.
                Lost::Events(_) | Lost::Command(_) => link.close(),
                // The connection is fine, and other chats use it. The chat tries again when it has something to send.
                Lost::Storage => {}
            }
        };
        tokio::spawn(watching.in_current_span());
    }
}
