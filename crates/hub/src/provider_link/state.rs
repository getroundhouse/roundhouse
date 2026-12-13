use protocol::model::{ProviderDeclaration, ProviderStatus};
use tokio::sync::watch;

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
pub(super) struct Reporting(watch::Sender<ProgramState>);

impl Reporting {
    pub(super) fn connecting(state: &watch::Sender<ProgramState>) -> Self {
        state.send_modify(|s| s.status = ProviderStatus::Connecting);
        Self(state.clone())
    }

    pub(super) fn connected(&self, declared: ProviderDeclaration) {
        self.0.send_replace(ProgramState { status: ProviderStatus::Connected, declared: Some(declared) });
    }
}

impl Drop for Reporting {
    fn drop(&mut self) {
        self.0.send_modify(|s| {
            s.status = if s.status == ProviderStatus::Connected {
                ProviderStatus::Disconnected
            } else {
                ProviderStatus::Failed
            };
        });
    }
}
