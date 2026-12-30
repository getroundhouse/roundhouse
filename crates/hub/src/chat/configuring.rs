use std::sync::Arc;

use protocol::capability::settings::{ModelCatalog, Settings, Speed};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{AgentDescription, AgentKind, ChatId, Rev, Title};
use protocol::prompt::ModelSelection;

use super::ChatSettings;
use crate::hub::{Hub, ModelContext};

impl Hub {
    /// Saved only once a running agent has agreed, so what's shown is never ahead of what's true.
    ///
    /// Refused unless the chat's kind takes the settings the change leaves it with, so this is the only check a change
    /// needs. The controls catch up with the revision this answers with.
    pub(crate) async fn configure_chat(
        self: &Arc<Self>,
        id: ChatId,
        kind: AgentKind,
        mut change: Settings,
        title: Option<Title>,
    ) -> Result<Rev, ApiError> {
        ChatSettings::keeps(&change)?;
        let chooses = change.model.is_some() || change.effort.is_some() || change.speed.is_some();
        // The agent may have to be asked what it offers, which the chat's own task can't wait for.
        let discovered = if chooses && self.agent_offer(kind)?.discovers_models() {
            Some(self.agent_for(kind, ModelContext::Chat(id.clone())).await?)
        } else {
            None
        };
        let hub = self.clone();
        let check = move |(selection, mode): (ModelSelection, _)| {
            if selection.agent != kind {
                return Err(ApiError::new(ErrorCode::Conflict, "the agent changed while choosing settings"));
            }
            ChatSettings::from_choice(selection, mode).validate_change(&hub, kind, &mut change, discovered)?;
            Ok(change)
        };
        self.scheduler(&id).await?.configure(title, check).await?;
        self.blocking(move |store| store.settings_revision(&id)).await
    }
}

impl ChatSettings {
    fn validate_change(
        self,
        hub: &Hub,
        kind: AgentKind,
        change: &mut Settings,
        discovered: Option<(AgentDescription, ModelCatalog)>,
    ) -> Result<(), ApiError> {
        if change.model.as_ref().is_some_and(|model| *model != self.model)
            && !self.speed.is_standard()
            && change.speed.is_none()
        {
            change.speed = Some(Speed::Standard);
        }
        match discovered {
            Some((description, catalog)) => {
                // Whoever asks, so a model the agent stopped offering can't be chosen as a full ID instead.
                if let Some(model) = &change.model
                    && catalog.offer(model).is_none()
                {
                    return Err(ApiError::new(ErrorCode::InvalidRequest, "the agent doesn't offer that model here"));
                }
                if let Some(model) = &change.model
                    && change.effort.is_none()
                {
                    change.effort = Some(catalog.effort_for_choice(model, Some(&self.effort)));
                }
                description
                    .takes(Some(&catalog), &self.changed(change).settings())
                    .map_err(|e| ApiError::new(ErrorCode::InvalidRequest, e.to_string()))?;
            }
            None => hub.offered(kind, &self.changed(change).settings())?,
        }
        Ok(())
    }
}
