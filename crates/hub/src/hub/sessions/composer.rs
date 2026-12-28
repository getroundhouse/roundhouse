use std::sync::Arc;

use protocol::capability::settings::Settings;
use protocol::client::sessions::SessionSelect;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::Session;
use protocol::prompt::{ComposerSelection, ModelSelection, SelectionOrigin};

use crate::hub::{Hub, ModelContext};
use crate::scheduling::Agents;
use crate::store::SessionLogin;

impl Hub {
    /// Choosing another agent only looks up its catalog. No account or conversation is reserved.
    pub(crate) async fn session_select(self: &Arc<Self>, request: SessionSelect) -> Result<Session, ApiError> {
        let SessionSelect { id, agent, model, effort, level_id, speed } = request;
        let chat = self.session_get(id.clone()).await?;
        let prefs = self.blocking(crate::store::Store::model_preferences).await?;
        let selection = if agent == chat.agent && model.is_none() && effort.is_none() && speed.is_none() {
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
            let offer = catalog
                .offer(&model)
                .ok_or_else(|| ApiError::new(ErrorCode::InvalidRequest, "the agent doesn't offer that model here"))?;
            let effort = effort.unwrap_or_else(|| catalog.effort_for_choice(&model, None));
            if !offer.takes_effort(&effort) {
                return Err(ApiError::new(ErrorCode::InvalidRequest, "the model doesn't offer that effort"));
            }
            let speed = speed.unwrap_or_else(|| offer.preferred_speed(prefs.usual_speed(agent, &model)));
            if !offer.offers_speed(&speed) {
                return Err(ApiError::new(ErrorCode::InvalidRequest, "the model doesn't offer that speed"));
            }
            ModelSelection { agent, model, effort, speed }
        };
        if level_id.is_some() && prefs.matching(&selection) != level_id {
            return Err(ApiError::new(ErrorCode::Conflict, "The level changed. Choose a model again."));
        }
        let origin = level_id.map_or(SelectionOrigin::Manual, SelectionOrigin::Level);
        let choice = ComposerSelection { selection, origin };
        self.change_session(move |store| store.set_composer(&id, &choice)).await
    }

    /// Whether the chat could go on with `choice` as it is now. The scheduler looks again before it changes the agent.
    pub(in crate::hub) async fn check_selection(
        self: &Arc<Self>,
        chat: &Session,
        choice: &ModelSelection,
    ) -> Result<(), ApiError> {
        if *choice == ModelSelection::execution(chat) {
            return Ok(());
        }
        let (mode, context) = if choice.agent == chat.agent {
            (chat.mode, ModelContext::Session(chat.id.clone()))
        } else {
            let agents = Agents::new(self.agents.iter().map(|offer| offer.description.clone()).collect());
            let (_, settings) = agents.change(chat.agent, choice, chat.mode).ok_or_else(|| {
                ApiError::new(ErrorCode::Unsupported, "this agent can't take over the chat in its approval mode")
            })?;
            self.selected_login(choice.agent, SessionLogin::NoneYet).await?;
            (settings.mode.unwrap_or(chat.mode), ModelContext::Workspace(chat.workspace_id.clone()))
        };
        let (description, catalog) = self.agent_for(choice.agent, context).await?;
        if catalog.offer(&choice.model).is_none() {
            return Err(ApiError::new(ErrorCode::InvalidRequest, "the agent doesn't offer that model here"));
        }
        let settings = Settings {
            model: Some(choice.model.clone()),
            effort: Some(choice.effort.clone()),
            mode: Some(mode),
            speed: (!choice.speed.is_standard()).then(|| choice.speed.clone()),
            ..Settings::default()
        };
        description
            .takes(Some(&catalog), &settings)
            .map_err(|e| ApiError::new(ErrorCode::InvalidRequest, e.to_string()))
    }
}
