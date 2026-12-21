//! What the hub does after it answers an agent's start: it makes the workspace, finds or makes its chat, gives the chat
//! what the agent asked for, and once setup has ended, sends the prompt from the asking chat. A hub that stops partway
//! carries on from the chat once it serves.

use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{Refusal, Session, StartedBy, WorkspaceId};
use tracing::{Instrument as _, error, warn};

use super::super::super::Hub;
use super::asking::Making;
use crate::attachment_files::FileFor;
use crate::session::ChatSettings;
use crate::spans;
use crate::store::{PendingStart, Store};

impl Hub {
    /// Making it failed, the follow of its start ends saying why, in the commit that removes it.
    pub(super) async fn make_started(self: Arc<Self>, making: Making) {
        let Making { repository, placement, workspace, mut names, base_ref, provider } = making;
        let made = self
            .prepare_new_workspace(&repository, &placement, workspace.clone(), &mut names, base_ref, provider.as_ref())
            .await;
        match made {
            Ok(ready) => self.carry_on_start(&ready.id).await,
            Err(e) => self.discard_workspace(&workspace, provider.as_ref(), &e.message).await,
        }
    }

    /// Carries on, once it serves, each start whose workspace an earlier hub made, from finding or making its chat.
    pub(crate) async fn carry_on_starts(self: Arc<Self>) {
        let ready = match self.blocking(Store::ready_starts).await {
            Ok(ready) => ready,
            Err(e) => {
                return error!(name: "start.unread", error = e.message, "Couldn't read the starts left to carry on");
            }
        };
        for workspace in ready {
            let (hub, span) = (self.clone(), spans::workspace(&workspace));
            tokio::spawn(async move { hub.carry_on_start(&workspace).await }.instrument(span));
        }
    }

    /// Finds or makes the chat of the start of `workspace`, which is ready, and gives it what the agent asked for. Once
    /// setup has ended, it queues the prompt there, from the asking chat, with its files made the chat's, and sends it.
    /// Where it can't go on, the follow of the start ends saying why, and the prompt isn't sent.
    async fn carry_on_start(self: &Arc<Self>, workspace: &WorkspaceId) {
        let id = workspace.clone();
        let start = match self.blocking(move |store| store.pending_start(&id)).await {
            Ok(Some(start)) => start,
            // The person archived it first.
            Ok(None) => return,
            Err(e) => return self.start_not_carried_on(workspace, &e).await,
        };
        let chat = match self.chat_for_start(workspace, &start).await {
            Ok(Some(chat)) => chat,
            Ok(None) => return,
            Err(e) => return self.start_not_carried_on(workspace, &e).await,
        };
        if let Err(why) = self.give_asked(&chat, &start).await {
            let (owned, session) = (workspace.clone(), chat.id.clone());
            let refused = self.blocking(move |store| store.start_settings_refused(&owned, &session, &why)).await;
            return match refused {
                Ok(told) => self.after_judging(told).await,
                Err(e) => self.start_not_carried_on(workspace, &e).await,
            };
        }
        // Agents shouldn't start in a half-prepared worktree, so the prompt waits in the start until then, where a
        // restart doesn't drop it.
        self.wait_for_setup(workspace).await;
        if let Err(e) = self.give_start_files(workspace, &chat.id, &start.files).await {
            return self.start_not_carried_on(workspace, &e).await;
        }
        let (owned, follow) = (workspace.clone(), start.follow.clone());
        let queued = match self.blocking(move |store| store.queue_start_prompt(&owned, &follow)).await {
            Ok(Some(queued)) => queued.session,
            // It went meanwhile, so nothing names the bytes just given to the chat.
            Ok(None) => {
                let given: Vec<_> = start.files.iter().map(|file| file.id.clone()).collect();
                return self.let_go_of_bytes(&FileFor::Session(chat.id.clone()), &given).await;
            }
            Err(e) => return self.start_not_carried_on(workspace, &e).await,
        };
        self.remove_start_files(workspace).await;
        let id = queued.id.clone();
        self.notify(HubNotice::Session(queued));
        self.send_the_hubs(&id).await;
    }

    /// Resume in the chat the start claimed. Before that, a client may already have opened a chat for the
    /// workspace, but a separate agent call always has its own prompt and must keep its own chat.
    async fn chat_for_start(
        self: &Arc<Self>,
        workspace: &WorkspaceId,
        start: &PendingStart,
    ) -> Result<Option<Session>, ApiError> {
        if let Some(id) = &start.session {
            return self.session_get(id.clone()).await.map(Some);
        }
        let chat = self.ensure_open_chat(workspace.clone(), start.agent, |s| s.started_by == StartedBy::Person).await?;
        if chat.agent != start.agent {
            let message = format!("the workspace already has a chat with {}", chat.agent.as_str());
            return Err(ApiError::new(ErrorCode::Conflict, message));
        }
        let (owned, follow, session) = (workspace.clone(), start.follow.clone(), chat.id.clone());
        let Some(kept) = self.blocking(move |store| store.start_chat_made(&owned, &follow, &session)).await? else {
            return Ok(None);
        };
        if start.follow_chat
            && let StartedBy::Session { session_id, .. } = &kept.session.started_by
        {
            self.announce_follows(session_id).await;
        }
        self.notify(HubNotice::Session(kept.session.clone()));
        Ok(Some(kept.session))
    }

    /// Setup can outlast a catalog refresh. Recheck the captured model and effort and use the
    /// nearest available speed. Never resolve the level again for a pending start.
    async fn give_asked(self: &Arc<Self>, chat: &Session, start: &PendingStart) -> Result<(), String> {
        if start.model.is_none() && start.effort.is_none() && start.mode.is_none() && start.speed.is_none() {
            return Ok(());
        }
        let context = crate::hub::ModelContext::Workspace(chat.workspace_id.clone());
        let (description, catalog) = self
            .agent_for(start.agent, context)
            .await
            .map_err(|e| Refusal::ModelsUnread { agent: start.agent, why: Some(e.message) }.fact())?;
        let mut asked = description
            .settings_for(Some(&catalog), start.model.clone(), start.effort.clone(), start.mode)
            .map_err(|refusal| refusal.fact())?;
        if let Some(speed) = &start.speed
            && let Some(offer) = asked.model.as_ref().and_then(|m| catalog.offer(m))
        {
            asked.speed = Some(offer.preferred_speed(speed));
        }
        let now = ChatSettings::of(chat);
        let configured = if now.clone().changed(&asked) == now {
            chat.clone()
        } else {
            self.session_configure(chat.id.clone(), asked).await.map_err(|e| e.message)?
        };
        if let Some(origin) = start.origin {
            self.seed_origin(configured, origin).await.map_err(|e| e.message)?;
        }
        Ok(())
    }

    /// Ends the follow of the start of `workspace`, which couldn't go on for `why`, and clears it.
    async fn start_not_carried_on(self: &Arc<Self>, workspace: &WorkspaceId, why: &ApiError) {
        let (owned, why) = (workspace.clone(), why.message.clone());
        match self.blocking(move |store| store.chat_not_started(&owned, &why)).await {
            Ok(told) => self.after_judging(told).await,
            Err(e) => {
                warn!(
                    name: "start.unended",
                    workspace_id = %workspace,
                    error = e.message,
                    "Couldn't end the follow of a start that couldn't go on"
                );
            }
        }
    }
}
