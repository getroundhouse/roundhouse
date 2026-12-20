use std::collections::HashMap;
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
            let id = draft.level.unwrap_or(prefs.start);
            let level = prefs.level(id).ok_or_else(|| ApiError::new(ErrorCode::Conflict, "Choose a level again."))?;
            let mut catalogs = HashMap::new();
            for choice in &level.choices {
                let agent = choice.agent;
                if self.agent_offer(agent).is_err() {
                    continue;
                }
                if let std::collections::hash_map::Entry::Vacant(slot) = catalogs.entry(agent) {
                    let models = match self.agent_for(agent, context.clone()).await {
                        Ok((_, models)) => Some(models),
                        Err(e) if matches!(e.code, ErrorCode::Conflict | ErrorCode::Unavailable) => None,
                        Err(e) => return Err(e),
                    };
                    slot.insert(models);
                }
                if let Some(selection) = catalogs[&agent].as_ref().and_then(|m| prefs.select(choice, m)) {
                    draft.level = Some(id);
                    draft.agent = Some(agent);
                    draft.model = Some(selection.model);
                    draft.effort = Some(selection.effort);
                    draft.speed = Some(selection.speed);
                    return Ok(());
                }
            }
            return Err(ApiError::new(ErrorCode::Unavailable, "No model at this level is available. Choose a model."));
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
        } else if draft.level.is_some() || draft.speed.is_some() {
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
        let selection = ModelSelection::execution(&chat);
        let origin = draft.level.map_or(SelectionOrigin::Manual, SelectionOrigin::Level);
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
