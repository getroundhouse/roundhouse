//! Choose a model at the destination before starting a chat. A level follows the person's
//! current order once. After that the start carries a concrete choice through setup.
use std::collections::HashMap;
use std::sync::Arc;

use protocol::capability::approvals::ModeChoice;
use protocol::capability::settings::Speed;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::AgentKind;
use protocol::model_scale::{ModelPreferences, ScaleLevel};
use protocol::prompt::{ModelSelection, SelectionOrigin};
use serde::Serialize;

use super::super::{Hub, ModelContext};
use crate::session::ChatSettings;
use crate::store::Store;

#[derive(Debug, PartialEq, Eq, Serialize)]
pub(in crate::hub) enum StartModel {
    Scale { level_number: Option<usize>, speed: Option<Speed> },
    Explicit(ModelSelection),
}

pub(in crate::hub) struct ChosenStart {
    pub(in crate::hub) agent: AgentKind,
    pub(in crate::hub) settings: ChatSettings,
    pub(in crate::hub) origin: SelectionOrigin,
}

impl Hub {
    pub(in crate::hub) async fn select_start(
        self: &Arc<Self>,
        context: ModelContext,
        request: StartModel,
        mode: Option<ModeChoice>,
    ) -> Result<ChosenStart, ApiError> {
        let (selection, origin) = match request {
            StartModel::Scale { level_number, speed } => {
                let prefs = self.blocking(Store::model_preferences).await?;
                let level = match level_number {
                    Some(n) => n.checked_sub(1).and_then(|i| prefs.levels.get(i)),
                    None => prefs.level(prefs.start_level_id),
                }
                .ok_or_else(|| {
                    ApiError::new(ErrorCode::InvalidRequest, "Use a model_scale_level from get_model_scale.")
                })?;
                let selection = self.choose_level(context, &prefs, level, speed.as_ref()).await?;
                (selection, SelectionOrigin::Level(level.id))
            }
            StartModel::Explicit(selection) => {
                let (_, models) = self.agent_for(selection.agent, context).await.map_err(|_| {
                    ApiError::new(
                        ErrorCode::Unavailable,
                        "This agent's catalog is unavailable here. Check get_model_catalog.",
                    )
                })?;
                if !models
                    .offer(&selection.model)
                    .is_some_and(|offer| offer.takes_effort(&selection.effort) && offer.offers_speed(&selection.speed))
                {
                    return Err(ApiError::new(
                        ErrorCode::InvalidRequest,
                        "This selection isn't available here. Copy a selection_id from get_model_catalog.",
                    ));
                }
                (selection, SelectionOrigin::Manual)
            }
        };
        let ModelSelection { agent, model, effort, speed } = selection;
        let description = self.agent(agent)?;
        let mode = match mode {
            Some(request) => request.among(description),
            None => description.default_mode(),
        }
        .ok_or_else(|| ApiError::new(ErrorCode::InvalidRequest, "The selected agent doesn't offer this mode."))?;
        Ok(ChosenStart { agent, settings: ChatSettings { model, mode, effort, speed }, origin })
    }

    pub(in crate::hub) async fn choose_level(
        self: &Arc<Self>,
        context: ModelContext,
        prefs: &ModelPreferences,
        level: &ScaleLevel,
        speed: Option<&Speed>,
    ) -> Result<ModelSelection, ApiError> {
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
            let Some(models) = catalogs[&agent].as_ref() else { continue };
            if let Some(mut selection) = prefs.select(choice, models) {
                if let Some(speed) = speed
                    && let Some(offer) = models.offer(&selection.model)
                {
                    selection.speed = offer.preferred_speed(speed);
                }
                return Ok(selection);
            }
        }
        Err(ApiError::new(ErrorCode::Unavailable, "No model at this level is available. Choose a model."))
    }
}
