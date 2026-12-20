use protocol::model::{ProviderDeclaration, ProviderStatus};
use protocol::provider::Feature;
use protocol::provider::machines::GithubCredentials;
use tokio::sync::watch;

use super::{ProgramProvider, Protocol};

impl ProgramProvider {
    pub(crate) fn state(&self) -> watch::Receiver<ProgramState> {
        self.state.subscribe()
    }

    pub(crate) fn github_credentials(&self) -> Option<GithubCredentials> {
        let current = self.connection.try_lock().ok()?;
        if *self.shut.borrow() {
            return None;
        }
        current.as_ref()?.github_credentials()
    }
}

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

    pub(super) fn github_credentials(&self) -> Option<GithubCredentials> {
        let state = self.state.borrow();
        let declared = state.declared.as_ref()?;
        if declared.capabilities.has(Feature::ProjectGithub) {
            return Some(GithubCredentials::Supplied);
        }
        // Goes at provider protocol 3. Provider 1 omitting ProjectGithub proves neither source.
        (self.protocol == Protocol::Two).then_some(GithubCredentials::Machine)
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
