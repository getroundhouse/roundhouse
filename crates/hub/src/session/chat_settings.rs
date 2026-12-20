use protocol::capability::approvals::ApprovalMode;
use protocol::capability::settings::{Effort, Settings, Speed};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{ModelName, Session};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ChatSettings {
    pub(crate) model: ModelName,
    pub(crate) mode: ApprovalMode,
    pub(crate) effort: Effort,
    pub(crate) speed: Speed,
}

impl ChatSettings {
    pub(crate) fn of(session: &Session) -> Self {
        ChatSettings {
            model: session.model.clone(),
            mode: session.mode,
            effort: session.effort.clone(),
            speed: session.speed.clone(),
        }
    }

    /// Refused where they name fewer than all three, as a kind's defaults can.
    pub(crate) fn named(settings: Settings) -> Result<Self, ApiError> {
        let left_out = |what| ApiError::new(ErrorCode::InvalidRequest, format!("the chat's settings name no {what}"));
        Ok(ChatSettings {
            model: settings.model.ok_or_else(|| left_out("model"))?,
            mode: settings.mode.ok_or_else(|| left_out("approval mode"))?,
            speed: settings.speed.unwrap_or_default(),
            effort: settings.effort.ok_or_else(|| left_out("effort"))?,
        })
    }

    pub(crate) fn settings(&self) -> Settings {
        Settings {
            model: Some(self.model.clone()),
            mode: Some(self.mode),
            effort: Some(self.effort.clone()),
            speed: (!self.speed.is_standard()).then(|| self.speed.clone()),
            ..Settings::default()
        }
    }

    /// `change` sets nothing else, which [`ChatSettings::keeps`] says.
    #[must_use]
    pub(crate) fn changed(self, change: &Settings) -> Self {
        ChatSettings {
            model: change.model.clone().unwrap_or(self.model),
            mode: change.mode.unwrap_or(self.mode),
            effort: change.effort.clone().unwrap_or(self.effort),
            speed: change.speed.clone().unwrap_or(self.speed),
        }
    }

    /// A chat's record keeps the model, mode, effort and speed.
    pub(crate) fn keeps(change: &Settings) -> Result<(), ApiError> {
        let Settings { model: _, mode: _, effort: _, speed: _, thinking, persona, style, verbosity, advisor, budget } =
            change;
        let others = thinking.is_some()
            || persona.is_some()
            || style.is_some()
            || verbosity.is_some()
            || advisor.is_some()
            || budget.is_some();
        if others {
            let message = "a chat keeps only its model, approval mode, effort and speed";
            return Err(ApiError::new(ErrorCode::InvalidRequest, message));
        }
        Ok(())
    }
}
