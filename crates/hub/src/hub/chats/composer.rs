use std::sync::Arc;

use protocol::client::chat_controls::ModelPick;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{AgentKind, ChatId, Rev};
use protocol::prompt::{ComposerSelection, ModelSelection, SelectionOrigin};

use crate::hub::{Hub, ModelContext};
use crate::store::Store;

impl Hub {
    /// A picker edit checks the offer. Only submitting a prompt needs a handoff or a free login.
    pub(crate) async fn choose_model(self: &Arc<Self>, id: ChatId, pick: ModelPick) -> Result<Rev, ApiError> {
        let key = id.clone();
        let target = self.blocking(move |store| store.prompt_target(&key)).await?;
        let ModelPick { agent, model, effort, speed, level_id } = pick;

        // Reset works even while the catalog is loading.
        let current = target.current;
        let selection = if level_id.is_none()
            && agent != AgentKind::Unknown
            && current.agent == agent
            && current.model == model
            && current.effort == effort
            && effort.known().is_some()
            && current.speed.id().is_some()
            && speed.as_ref() == Some(&current.speed)
        {
            current
        } else {
            let context = if agent == current.agent {
                ModelContext::Chat(id.clone())
            } else {
                ModelContext::Workspace(target.workspace)
            };
            let (_, catalog) = self.agent_for(agent, context).await?;
            let offer = catalog
                .offer(&model)
                .ok_or_else(|| ApiError::new(ErrorCode::InvalidRequest, "the agent doesn't offer that model here"))?;
            if !offer.takes_effort(&effort) {
                return Err(ApiError::new(ErrorCode::InvalidRequest, "the model doesn't offer that effort"));
            }
            let speed = if let Some(speed) = speed {
                speed
            } else {
                let prefs = self.blocking(Store::model_preferences).await?;
                offer.preferred_speed(prefs.usual_speed(agent, &model))
            };
            if !offer.offers_speed(&speed) {
                return Err(ApiError::new(ErrorCode::InvalidRequest, "the model doesn't offer that speed"));
            }
            ModelSelection { agent, model, effort, speed }
        };
        let origin = level_id.map_or(SelectionOrigin::Manual, SelectionOrigin::Level);
        let choice = ComposerSelection { selection, origin };
        self.committing(move |store| store.write_composer(&id, &choice, None)).await
    }
}
