use protocol::model::{ProviderDeclaration, ProviderStatus};
use tokio::sync::watch;

use super::Protocol;

#[derive(Clone)]
pub(crate) struct ProgramState {
    pub(crate) status: ProviderStatus,
    pub(crate) declared: Option<ProviderDeclaration>,
}

impl ProgramState {
    pub(super) fn starting() -> Self {
        Self { status: ProviderStatus::Connecting, declared: None }
    }
}

/// Owned first by the attempt, then by the open connection. A cancelled hello drops it too.
pub(super) struct Reporting {
    state: watch::Sender<ProgramState>,
    protocol: Protocol,
}

impl Reporting {
    pub(super) fn connecting(state: &watch::Sender<ProgramState>, protocol: Protocol) -> Self {
        state.send_modify(|s| s.status = ProviderStatus::Connecting);
        Self { state: state.clone(), protocol }
    }

    pub(super) fn connected(&self, declared: ProviderDeclaration) {
        self.state.send_replace(ProgramState { status: ProviderStatus::Connected, declared: Some(declared) });
    }
}

impl Drop for Reporting {
    fn drop(&mut self) {
        self.state.send_modify(|s| {
            // Provider 1 keeps the last answer for machine targets when a program goes offline.
            if self.protocol == Protocol::Two {
                s.declared = None;
            }
            s.status = if s.status == ProviderStatus::Connected {
                ProviderStatus::Disconnected
            } else {
                ProviderStatus::Failed
            };
        });
    }
}
