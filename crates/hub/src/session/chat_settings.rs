use protocol::capability::approvals::ApprovalMode;
use protocol::capability::settings::{Effort, Settings};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{ModelName, Session};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ChatSettings {
    pub(crate) model: ModelName,
    pub(crate) mode: ApprovalMode,
    pub(crate) effort: Effort,
}

impl ChatSettings {
    pub(crate) fn of(session: &Session) -> Self {
        ChatSettings { model: session.model.clone(), mode: session.mode, effort: session.effort.clone() }
    }

    /// Refused where they name fewer than all three, as a kind's defaults can.
    pub(crate) fn named(settings: Settings) -> Result<Self, ApiError> {
        let left_out = |what| ApiError::new(ErrorCode::InvalidRequest, format!("the chat's settings name no {what}"));
        Ok(ChatSettings {
            model: settings.model.ok_or_else(|| left_out("model"))?,
            mode: settings.mode.ok_or_else(|| left_out("approval mode"))?,
            effort: settings.effort.ok_or_else(|| left_out("effort"))?,
        })
    }

    pub(crate) fn settings(&self) -> Settings {
        Settings {
            model: Some(self.model.clone()),
            mode: Some(self.mode),
            effort: Some(self.effort.clone()),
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
        }
    }

    /// A chat's record keeps only the model, the mode and the effort.
    pub(crate) fn keeps(change: &Settings) -> Result<(), ApiError> {
        let Settings { model: _, mode: _, effort: _, speed, thinking, persona, style, verbosity, advisor, budget } =
            change;
        let others = speed.is_some()
            || thinking.is_some()
            || persona.is_some()
            || style.is_some()
            || verbosity.is_some()
            || advisor.is_some()
            || budget.is_some();
        if others {
            let message = "a chat keeps only its model, approval mode and effort";
            return Err(ApiError::new(ErrorCode::InvalidRequest, message));
        }
        Ok(())
    }
}
