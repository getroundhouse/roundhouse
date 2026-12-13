use std::sync::Arc;

use protocol::client::{ApiError, HubNotice};
use protocol::model::{ConfiguredProvider, ProviderDeclaration, ProviderName, ProviderStatus};
use tracing::warn;

use super::Hub;
use super::observations::{Keeper, ProviderDeclared};
use crate::provider_link::ProgramState;
use crate::store::Store;

impl Hub {
    /// Before serving clients. The local provider already knows its environment. Providers report independently
    /// as their connections open and close, so a slow hello holds up neither startup nor a subscription.
    pub(crate) async fn publish_providers(self: &Arc<Self>) {
        for (name, is_default, provider) in self.providers.configured() {
            let Some(program) = self.providers.program(name) else {
                let state = match provider.environment().await {
                    Ok(environment) => ProgramState {
                        status: ProviderStatus::Connected,
                        declared: Some(ProviderDeclaration { capabilities: provider.capabilities(), environment }),
                    },
                    Err(error) => {
                        warn!(name: "provider.environment_failed", provider = %name, %error, "Couldn't read the provider's environment");
                        ProgramState { status: ProviderStatus::Failed, declared: None }
                    }
                };
                self.report_provider(name, is_default, state).await;
                continue;
            };
            let mut changes = program.state();
            let initial = changes.borrow_and_update().clone();
            self.report_provider(name, is_default, initial).await;
            let (hub, name) = (Arc::downgrade(self), name.clone());
            tokio::spawn(async move {
                while changes.changed().await.is_ok() {
                    let Some(hub) = hub.upgrade() else { return };
                    let state = changes.borrow_and_update().clone();
                    hub.report_provider(&name, is_default, state).await;
                }
            });
        }
    }

    async fn report_provider(&self, name: &ProviderName, is_default: bool, state: ProgramState) {
        if let Err(error) = self.record_provider(name, is_default, state).await {
            warn!(name: "provider.unrecorded", provider = %name, error = error.message, "Couldn't record the provider's state");
        }
    }

    async fn record_provider(
        &self,
        name: &ProviderName,
        is_default: bool,
        state: ProgramState,
    ) -> Result<(), ApiError> {
        // Listing takes this lock first too, so a reconnect gets the matching declaration and status.
        let mut records = self.provider_records.lock().await;
        let now = self.now_ms();
        if state.status == ProviderStatus::Connected {
            self.observation_kept_by::<ProviderDeclared>(name.clone(), Keeper::Hub).await.result()?;
        } else {
            self.observation_no_longer_kept_by::<ProviderDeclared>(name.clone(), Keeper::Hub, now).await.result()?;
        }
        // A short-lived connection can have already closed when we first see its declaration.
        // A failed retry alone never makes the last successful read newer.
        if let Some(declaration) = state.declared
            && (state.status == ProviderStatus::Connected
                || self.observation_value::<ProviderDeclared>(name).as_ref() != Some(&declaration))
        {
            self.observation_read::<ProviderDeclared>(name.clone(), declaration, now).await.result()?;
        }
        let previous = records.iter_mut().find(|r| r.name == *name);
        if previous.as_ref().is_some_and(|r| r.status == state.status && r.is_default == is_default) {
            return Ok(());
        }
        let rev = self.blocking(Store::next_rev).await?;
        let record = ConfiguredProvider {
            kind: self.providers.kinds.get(name).cloned(),
            name: name.clone(),
            is_default,
            status: state.status,
            rev,
        };
        if let Some(previous) = previous {
            *previous = record.clone();
        } else {
            records.push(record.clone());
        }
        self.notify(HubNotice::Provider(record));
        Ok(())
    }
}
