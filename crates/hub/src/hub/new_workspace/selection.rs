use std::sync::Arc;

use protocol::capability::settings::Settings;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{NewWorkspaceDraftToKeep, ProjectId, Session};
use protocol::prompt::{ComposerSelection, ModelSelection, SelectionOrigin};

use crate::hub::{Hub, ModelContext};

impl Hub {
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

    pub(super) async fn first_origin(
        &self,
        chat: Session,
        draft: &NewWorkspaceDraftToKeep,
    ) -> Result<Session, ApiError> {
        if draft.agent.is_none() || draft.model.is_none() {
            return Ok(chat);
        }
        let origin = draft.level_id.map_or(SelectionOrigin::Manual, SelectionOrigin::Level);
        self.seed_origin(chat, origin).await
    }

    pub(in crate::hub) async fn seed_origin(
        &self,
        chat: Session,
        origin: SelectionOrigin,
    ) -> Result<Session, ApiError> {
        let selection = ModelSelection::execution(&chat);
        let choice = ComposerSelection { selection: selection.clone(), origin };
        let before = ComposerSelection { selection, origin: SelectionOrigin::Unknown };
        self.change_session(move |store| store.write_composer(&chat.id, &choice, Some(&before))).await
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
