use client_core::transcript_log::PromptState;
use gpui_kit::SharedString;

/// Where a prompt stands, and what its row says until the agent has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Standing {
    pub(crate) state: PromptState,
    /// What keeps the hub from sending it, or from knowing whether it arrived.
    pub(crate) waiting_for: Option<SharedString>,
}

impl Standing {
    pub(crate) const TAKEN: Self = Self { state: PromptState::Taken, waiting_for: None };

    pub(crate) fn faint(&self) -> bool {
        self.state != PromptState::Taken
    }

    /// `never_got` is for an agent that certainly never had it.
    pub(crate) fn note(&self, never_got: &'static str) -> Option<SharedString> {
        match self.state {
            PromptState::Taken => None,
            PromptState::Waiting => self.waiting_for.clone(),
            PromptState::Dropped => Some(never_got.into()),
            PromptState::Unconfirmed { withdrawn: false } => {
                Some("Couldn’t confirm delivery. The agent may have read this.".into())
            }
            PromptState::Unconfirmed { withdrawn: true } => {
                Some("Stopped before delivery was confirmed. The agent may have read this.".into())
            }
        }
    }

    pub(crate) fn can_resend(&self) -> bool {
        matches!(self.state, PromptState::Dropped | PromptState::Unconfirmed { .. })
    }
}
