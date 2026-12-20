use std::sync::Arc;

use protocol::capability::settings::Speed;
use protocol::client::sessions::SessionSelect;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::Session;
use protocol::prompt::{ComposerSelection, ModelSelection, SelectionOrigin};

use crate::hub::{Hub, ModelContext};

impl Hub {
    /// Choosing another agent only looks up its catalog. No account or conversation is reserved.
    pub(crate) async fn session_select(self: &Arc<Self>, request: SessionSelect) -> Result<Session, ApiError> {
        let SessionSelect { id, agent, model, effort } = request;
        let chat = self.session_get(id.clone()).await?;
        let selection = if agent == chat.agent && model.is_none() && effort.is_none() {
            ModelSelection::execution(&chat)
        } else {
            let context = if agent == chat.agent {
                ModelContext::Session(id.clone())
            } else {
                ModelContext::Workspace(chat.workspace_id)
            };
            let (description, catalog) = self.agent_for(agent, context).await?;
            let model = model
                .or_else(|| description.defaults(Some(&catalog)).model)
                .ok_or_else(|| ApiError::new(ErrorCode::Unavailable, "there is no model available"))?;
            if catalog.label(&model).is_none() {
                return Err(ApiError::new(ErrorCode::InvalidRequest, "the agent doesn't offer that model here"));
            }
            let effort = effort.unwrap_or_else(|| catalog.effort_for_choice(&model, None));
            if !catalog.offers_effort(&model, &effort) {
                return Err(ApiError::new(ErrorCode::InvalidRequest, "the model doesn't offer that effort"));
            }
            ModelSelection { agent, model, effort, speed: Speed::Standard }
        };
        let choice = ComposerSelection { selection, origin: SelectionOrigin::Manual };
        self.change_session(move |store| store.set_composer(&id, &choice)).await
    }
}
