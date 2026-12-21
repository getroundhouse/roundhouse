use std::sync::Arc;

use protocol::client::providers::{Configurations, Display};
use protocol::client::{ApiError, HubNotice};
use protocol::model::{ConfiguredProvider, ProviderDeclaration, ProviderName, ProviderStatus, Rev};
use tracing::warn;

use super::Hub;
use super::observations::{Keeper, ProviderDeclared};
use crate::provider_link::ProgramState;
use crate::store::{Scan, Store};

impl Hub {
    pub(crate) fn provider_changes(&self) -> tokio::sync::watch::Receiver<()> {
        self.provider_changes.subscribe()
    }

    pub(crate) async fn provider_configurations(&self, scan: Scan) -> Result<Configurations, ApiError> {
        // Writers hold this lock from allocating the revision through both sides of a default switch.
        // A removal or a declaration can be newer than every remaining configuration.
        let records = self.provider_records.lock().await;
        let through = self.blocking(move |store| store.current_rev_for(&scan)).await?;
        let display = records
            .iter()
            .filter_map(|row| {
                let last = self.observation_value::<ProviderDeclared>(&row.name)?;
                Some((row.name.clone(), Display::from(&last)))
            })
            .collect();
        let mut items = records.clone();
        drop(records);
        items.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(Configurations { through, items, display })
    }

    /// Before serving clients. The local provider already knows its environment. Providers report independently
    /// as their connections open and close, so a slow hello holds up neither startup nor a subscription.
    pub(crate) async fn publish_providers(self: &Arc<Self>) {
        let providers = self.providers();
        for (name, _, provider) in providers.configured() {
            if let Some(program) = providers.program(name) {
                self.watch_provider(name, program).await;
            } else {
                self.publish_builtin(name, provider).await;
            }
        }
    }

    pub(super) async fn publish_builtin(&self, name: &ProviderName, provider: &dyn providers::Provider) {
        let state = match provider.environment().await {
            Ok(environment) => ProgramState {
                status: ProviderStatus::Connected,
                declared: Some(ProviderDeclaration {
                    info: provider.info().await,
                    capabilities: provider.capabilities(),
                    environment,
                }),
            },
            Err(error) => {
                warn!(name: "provider.environment_failed", provider = %name, %error, "Couldn't read the provider's environment");
                ProgramState { status: ProviderStatus::Failed, declared: None }
            }
        };
        self.report_provider(name, None, state).await;
    }

    pub(super) async fn watch_provider(
        self: &Arc<Self>,
        name: &ProviderName,
        program: &Arc<crate::provider_link::ProgramProvider>,
    ) {
        let mut changes = program.state();
        let initial = changes.borrow_and_update().clone();
        self.report_provider(name, Some(program), initial).await;
        let (hub, name, program) = (Arc::downgrade(self), name.clone(), Arc::downgrade(program));
        tokio::spawn(async move {
            while changes.changed().await.is_ok() {
                let (Some(hub), Some(program)) = (hub.upgrade(), program.upgrade()) else { return };
                let state = changes.borrow_and_update().clone();
                hub.report_provider(&name, Some(&program), state).await;
            }
        });
    }

    async fn report_provider(
        &self,
        name: &ProviderName,
        program: Option<&Arc<crate::provider_link::ProgramProvider>>,
        state: ProgramState,
    ) {
        if let Err(error) = self.record_provider(name, program, state).await {
            warn!(name: "provider.unrecorded", provider = %name, error = error.message, "Couldn't record the provider's state");
        }
        // A hello can change display details even if recording the status fails.
        self.provider_changes.send_replace(());
        self.model_lists.notify_catalog_changed();
    }

    async fn record_provider(
        &self,
        name: &ProviderName,
        program: Option<&Arc<crate::provider_link::ProgramProvider>>,
        state: ProgramState,
    ) -> Result<(), ApiError> {
        // Listing takes this lock first too, so a reconnect gets the matching declaration and status.
        let mut records = self.provider_records.lock().await;
        let providers = self.providers();
        if providers.get(name).is_none()
            || program.is_some_and(|source| !providers.program(name).is_some_and(|p| Arc::ptr_eq(p, source)))
        {
            return Ok(());
        }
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
        if !records.iter().any(|r| r.name == *name && r.status == state.status) {
            let rev = self.blocking(Store::next_rev).await?;
            self.publish_connection(&mut records, name, state.status, rev);
        }
        Ok(())
    }

    pub(super) fn publish_connection(
        &self,
        records: &mut Vec<ConfiguredProvider>,
        name: &ProviderName,
        status: ProviderStatus,
        rev: Rev,
    ) {
        let providers = self.providers();
        let is_default = providers.for_new_workspace().is_ok_and(|(n, _)| n == name);
        let settings = providers.editable().then(|| providers.settings(name));
        let previous = records.iter_mut().find(|r| r.name == *name);
        let record = ConfiguredProvider {
            kind: providers.kinds.get(name).cloned(),
            settings,
            name: name.clone(),
            is_default,
            status,
            rev,
        };
        if let Some(previous) = previous {
            *previous = record.clone();
        } else {
            records.push(record.clone());
        }
        self.notify(HubNotice::Provider(record));
    }
}

#[cfg(test)]
impl Hub {
    pub(crate) async fn with_saved_providers(dir: &std::path::Path, file: serde_json::Value) -> Arc<Self> {
        let hub = super::tests::hub_in(dir);
        *hub.providers.write() = Arc::new(crate::provider_set::tests::loaded(dir, Some(file.to_string())));
        hub.publish_providers().await;
        hub
    }
}
