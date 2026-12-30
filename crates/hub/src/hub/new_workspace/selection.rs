use std::sync::Arc;

use protocol::capability::settings::Settings;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{ChatId, NewWorkspaceDraftToKeep, ProjectId, WorkspaceId};
use protocol::prompt::{ComposerSelection, ModelSelection, SelectionOrigin};

use crate::hub::{Hub, ModelContext};

impl Hub {
    pub(super) async fn first_chat(
        self: &Arc<Self>,
        workspace: &WorkspaceId,
        draft: &NewWorkspaceDraftToKeep,
    ) -> Result<(ChatId, ModelSelection, Option<ApiError>), ApiError> {
        let kind = draft.agent.unwrap_or_else(|| self.new_chat_kind());
        let chat = self.ensure_open_chat(workspace.clone(), kind, |_| true).await?;
        let id = chat.clone();
        let (selection, mode) = self.blocking(move |store| store.chat_settings(&id)).await?;
        if draft.agent.is_some_and(|agent| agent != selection.agent) {
            let why = ApiError::new(ErrorCode::Conflict, "the workspace already has a chat with another agent");
            return Ok((chat, selection, Some(why)));
        }
        let now = crate::chat::ChatSettings::from_choice(selection.clone(), mode);
        let mut chosen = first_settings(draft);
        chosen.speed = draft.speed.clone();
        if now.clone().changed(&chosen) == now {
            return Ok((chat, selection, None));
        }
        if let Err(error) = self.configure_chat(chat.clone(), selection.agent, chosen, None).await {
            // If the catalog changed, keep a returned draft in plan mode even when no app has its chat open.
            if let Some(plan) = draft.mode.filter(|plan| plan.plan && *plan != mode) {
                let only_mode = Settings { mode: Some(plan), ..Settings::default() };
                if let Err(refusal) = self.configure_chat(chat.clone(), selection.agent, only_mode, None).await {
                    return Ok((chat, selection, Some(refusal)));
                }
            }
            return Ok((chat, selection, Some(error)));
        }
        let id = chat.clone();
        let selected = self.blocking(move |store| store.chat_selection(&id)).await?;
        Ok((chat, selected, None))
    }

    pub(in crate::hub) async fn seed_origin(
        &self,
        id: ChatId,
        selection: ModelSelection,
        origin: SelectionOrigin,
    ) -> Result<(), ApiError> {
        let choice = ComposerSelection { selection: selection.clone(), origin };
        let before = ComposerSelection { selection, origin: SelectionOrigin::Unknown };
        self.committing(move |store| store.write_composer(&id, &choice, Some(&before))).await?;
        Ok(())
    }

    /// A client can send the exact preview, or leave the whole choice to the hub. Only the latter
    /// consults the priority list. An explicit model that disappeared must never fall through it.
    pub(super) async fn choose_first(
        self: &Arc<Self>,
        project: &ProjectId,
        draft: &mut NewWorkspaceDraftToKeep,
    ) -> Result<(), ApiError> {
        let context = ModelContext::Project { project: project.clone(), provider: draft.provider.clone() };
        if draft.agent.is_none() && draft.model.is_none() && draft.effort.is_none() && draft.speed.is_none() {
            let prefs = self.blocking(crate::store::Store::model_preferences).await?;
            let level_id = draft.level_id.unwrap_or(prefs.start_level_id);
            let level =
                prefs.level(level_id).ok_or_else(|| ApiError::new(ErrorCode::Conflict, "Choose a level again."))?;
            let selection = self.choose_level(context, &prefs, level, None).await?;
            draft.level_id = Some(level_id);
            draft.agent = Some(selection.agent);
            draft.model = Some(selection.model);
            draft.effort = Some(selection.effort);
            draft.speed = Some(selection.speed);
            return Ok(());
        }
        if let (Some(agent), Some(model)) = (draft.agent, draft.model.as_ref()) {
            let (description, catalog) = self.agent_for(agent, context).await?;
            let offer = catalog.offer(model).ok_or_else(|| {
                ApiError::new(
                    ErrorCode::InvalidRequest,
                    "the selected model is no longer offered; choose another before sending",
                )
            })?;
            if draft.speed.is_none() {
                let prefs = self.blocking(crate::store::Store::model_preferences).await?;
                draft.speed = Some(offer.preferred_speed(prefs.usual_speed(agent, model)));
            }
            description
                .takes(Some(&catalog), &first_settings(draft))
                .map_err(|e| ApiError::new(ErrorCode::InvalidRequest, e.to_string()))?;
        } else if draft.level_id.is_some() || draft.speed.is_some() {
            return Err(ApiError::new(ErrorCode::InvalidRequest, "Choose an agent and model."));
        }
        Ok(())
    }
}

pub(super) fn first_settings(draft: &NewWorkspaceDraftToKeep) -> Settings {
    Settings {
        model: draft.model.clone(),
        effort: draft.effort.clone(),
        mode: draft.mode,
        speed: draft.speed.clone().filter(|speed| !speed.is_standard()),
        ..Settings::default()
    }
}
