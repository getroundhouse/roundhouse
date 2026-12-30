use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{Refusal, StartedBy, WorkspaceId};
use protocol::prompt::Prompt;
use tracing::{Instrument as _, error, warn};

use super::super::super::Hub;
use super::asking::Making;
use crate::attachment_files::FileFor;
use crate::chat::ChatSettings;
use crate::spans;
use crate::store::{Chat, PendingStart, Store};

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
    pub(in super::super) async fn carry_on_starts(self: Arc<Self>) {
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

    /// Finds or makes the chat of the start of `workspace`, which is ready, gives it what the agent asked for and sends
    /// it the prompt, which waits there for setup. Where it can't go on, the follow of the start ends saying why, and
    /// the prompt isn't sent.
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
            let (owned, chat) = (workspace.clone(), chat.id.clone());
            let refused = self.blocking(move |store| store.start_settings_refused(&owned, &chat, &why)).await;
            return match refused {
                Ok(told) => self.after_judging(told).await,
                Err(e) => self.start_not_carried_on(workspace, &e).await,
            };
        }
        if let Err(e) = self.give_start_files(workspace, &chat.id, &start.files).await {
            return self.start_not_carried_on(workspace, &e).await;
        }
        let (owned, follow) = (workspace.clone(), start.follow.clone());
        match self.judging(move |store| store.send_start_prompt(&owned, &follow)).await {
            Ok(true) if start.initial_title.is_some() => {}
            Ok(true) => {
                let prompt = Prompt::carrying(start.prompt, start.files);
                self.title_from_prompt(&chat.id, workspace, &prompt).await;
            }
            // It went meanwhile, so nothing names the bytes just given to the chat.
            Ok(false) => {
                let given: Vec<_> = start.files.iter().map(|file| file.id.clone()).collect();
                self.let_go_of_bytes(&FileFor::Chat(chat.id), &given).await;
            }
            Err(e) => self.start_not_carried_on(workspace, &e).await,
        }
    }

    /// Resume in the chat the start claimed. Before that, a client may already have opened a chat for the
    /// workspace, but a separate agent call always has its own prompt and must keep its own chat.
    async fn chat_for_start(
        self: &Arc<Self>,
        workspace: &WorkspaceId,
        start: &PendingStart,
    ) -> Result<Option<Chat>, ApiError> {
        if let Some(id) = &start.chat {
            let id = id.clone();
            return self.blocking(move |store| store.chat(&id)).await.map(Some);
        }
        let chat = self.ensure_open_chat(workspace.clone(), start.agent, |s| s.started_by == StartedBy::Person).await?;
        let id = chat.clone();
        let agent = self.blocking(move |store| store.chat_selection(&id)).await?.agent;
        if agent != start.agent {
            let message = format!("the workspace already has a chat with {}", agent.as_str());
            return Err(ApiError::new(ErrorCode::Conflict, message));
        }
        let (owned, follow) = (workspace.clone(), start.follow.clone());
        self.blocking(move |store| store.start_chat_made(&owned, &follow, &chat)).await
    }

    /// Setup can outlast a catalog refresh. Recheck the captured model and effort and use the
    /// nearest available speed. Never resolve the level again for a pending start.
    async fn give_asked(self: &Arc<Self>, chat: &Chat, start: &PendingStart) -> Result<(), String> {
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
        let id = chat.id.clone();
        let (selection, mode) = self.blocking(move |store| store.chat_settings(&id)).await.map_err(|e| e.message)?;
        if selection.agent != start.agent {
            return Err("the agent changed while starting the workspace".into());
        }
        let now = ChatSettings::from_choice(selection, mode);
        if now.clone().changed(&asked) != now {
            self.configure_chat(chat.id.clone(), start.agent, asked, None).await.map_err(|e| e.message)?;
        }
        if let Some(origin) = start.origin {
            let id = chat.id.clone();
            let selection = self.blocking(move |store| store.chat_selection(&id)).await.map_err(|e| e.message)?;
            self.seed_origin(chat.id.clone(), selection, origin).await.map_err(|e| e.message)?;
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
