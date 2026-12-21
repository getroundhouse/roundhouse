//! A connection retains its identity when its display name, access or machine sizes change.
use std::sync::Arc;
use std::time::Instant;

use protocol::client::machines::{ChangeProvider, ProviderChange};
use protocol::client::providers::TestOutcome;
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{ConfiguredProvider, ProjectId, ProviderName, ProviderSettings, ProviderStatus, RecordKey, Rev};
use protocol::provider::Feature;
use providers::Provider;

use super::Hub;
use super::observations::{ProviderDeclared, ProviderImages};
use crate::error::provider_failed;
use crate::provider_link::{PROGRAM_GRACE, ProbeError};
use crate::provider_set::ProviderSet;

fn invalid(why: &str) -> ApiError {
    ApiError::new(ErrorCode::InvalidRequest, why)
}

impl Hub {
    pub(super) fn project_provider(
        &self,
        project: &ProjectId,
        name: &ProviderName,
    ) -> Result<Arc<dyn Provider>, ApiError> {
        let providers = self.providers();
        if !providers.available(name, project) {
            return Err(invalid("This project can’t use that provider."));
        }
        providers
            .get(name)
            .ok_or_else(|| ApiError::new(ErrorCode::Unavailable, "This provider is no longer available."))
    }

    /// A saved label or default can change during the check. Only the original connection can answer it.
    pub(crate) async fn test_provider(
        &self,
        name: &ProviderName,
        deadline: Instant,
    ) -> Result<TestOutcome, ProbeError> {
        let configured = self.providers();
        let Some(provider) = configured.get(name) else { return Ok(TestOutcome::Missing) };
        let current = || self.providers().get(name).is_some_and(|p| Arc::ptr_eq(&provider, &p));
        let answer = if let Some(program) = configured.program(name) {
            // Pin the child that supplied the environment through the last inventory page.
            program.probe(deadline).await
        } else {
            match provider.environment().await {
                Err(error) => Err(ProbeError::Environment(error)),
                Ok(_) if name.is_local() => Ok(()),
                Ok(_) if !current() => return Ok(TestOutcome::Missing),
                Ok(_) if tokio::time::Instant::now().into_std() >= deadline => Err(ProbeError::Timeout),
                Ok(_) => provider.list().await.map(drop).map_err(ProbeError::Inventory),
            }
        };
        if !current() {
            return Ok(TestOutcome::Missing);
        }
        answer.map(|()| TestOutcome::Reachable)
    }

    pub(crate) async fn change_provider(self: &Arc<Self>, mut request: ChangeProvider) -> Result<(), ApiError> {
        // Goes at client protocol 8. Keep the JSON test's original calls and provider error text for clients on 6.
        if request.change == ProviderChange::Test {
            let provider = self.provider(&request.name)?;
            provider.environment().await.map_err(|e| provider_failed(&e))?;
            if !request.name.is_local() {
                provider.list().await.map_err(|e| provider_failed(&e))?;
            }
            return Ok(());
        }
        if let ProviderChange::AddMicrosandbox { settings, .. } = &mut request.change {
            // The add form supplies a display name. Only the hub allocates a connection ID.
            settings.label.get_or_insert_with(|| request.name.to_string());
            request.name = super::new_id().into();
        }
        let hub = self.clone();
        // Finish publishing a committed edit even if the requesting client disconnects.
        tokio::spawn(async move { hub.edit_provider(request).await })
            .await
            .map_err(|e| crate::error::internal(e.to_string()))?
    }

    async fn edit_provider(self: &Arc<Self>, request: ChangeProvider) -> Result<(), ApiError> {
        // Serialize only committing and publishing settings with the provider feed. Starts and
        // machine operations never take this lock, and no provider is contacted under it.
        let mut records = self.provider_records.lock().await;
        let before = self.providers();
        let name = request.name.clone();
        let adding = matches!(request.change, ProviderChange::AddMicrosandbox { .. });
        let removing = request.change == ProviderChange::Remove;
        let previous = records.iter().find(|p| p.name == name);
        if previous.map(|p| p.rev) != request.expected || previous.is_none() != adding {
            return Err(ApiError::new(ErrorCode::Conflict, "The provider changed. Review it and try again."));
        }
        self.check_edit(&request, &before)?;
        let providers = Arc::new(before.edited(&request)?);
        let saved = self.blocking(move |store| store.save_provider(&request)).await?.map_err(invalid)?;
        *self.providers.write() = providers.clone();
        for project in saved.projects {
            self.notify(HubNotice::Project(project));
        }
        self.refresh_connections(&mut records, &name, removing, saved.rev);
        self.provider_changes.send_replace(());
        self.model_lists.notify_catalog_changed();
        drop(records);
        if adding && let Some(program) = providers.program(&name) {
            self.watch_provider(&name, program).await;
            let program = program.clone();
            tokio::spawn(async move {
                let _ = program.say_hello().await;
            });
        }
        if adding
            && providers.program(&name).is_none()
            && let Some(provider) = providers.get(&name)
        {
            self.publish_builtin(&name, provider.as_ref()).await;
        }
        if removing {
            self.holding_observations().await.forget_model_lists(|key| key.provider() == Some(&name)).await;
            self.observation_gone::<ProviderDeclared>(name.clone()).await;
            self.observation_gone::<ProviderImages>(name.clone()).await;
            if let Some(program) = before.program(&name) {
                program.shut_down(PROGRAM_GRACE).await;
            }
        }
        Ok(())
    }

    fn refresh_connections(
        &self,
        records: &mut Vec<ConfiguredProvider>,
        name: &ProviderName,
        removing: bool,
        rev: Rev,
    ) {
        if removing {
            records.retain(|p| p.name != *name);
            self.notify(HubNotice::Removed { record: RecordKey::Provider { name: name.clone() }, rev });
            return;
        }
        let providers = self.providers();
        if let Ok((default, _)) = providers.for_new_workspace()
            && let Some(previous) = records.iter().find(|p| p.is_default && p.name != *default)
        {
            let (old, status) = (previous.name.clone(), previous.status);
            self.publish_connection(records, &old, status, rev);
        }
        let status = records.iter().find(|p| p.name == *name).map_or(ProviderStatus::Connecting, |p| p.status);
        self.publish_connection(records, name, status, rev);
    }

    fn check_edit(&self, request: &ChangeProvider, providers: &ProviderSet) -> Result<(), ApiError> {
        let name = &request.name;
        let current = providers.settings(name);
        let default = providers.for_new_workspace().is_ok_and(|(n, _)| n == name);
        let restricts = match &request.change {
            ProviderChange::MakeDefault if current.project.is_none() => return Ok(()),
            ProviderChange::MakeDefault => return Err(invalid("The hub default must be available to all projects.")),
            ProviderChange::Remove if default || name.is_local() => {
                return Err(invalid("Local and the hub default can’t be removed."));
            }
            ProviderChange::Remove => true,
            ProviderChange::AddMicrosandbox { settings, .. } | ProviderChange::Save { settings, .. } => {
                check_profile(name, settings, providers, default)?;
                settings.project.is_some() && settings.project != current.project
            }
            ProviderChange::Test | ProviderChange::Unknown => return Err(invalid("Unknown provider change.")),
        };
        if restricts && self.base_image_gates.busy(name) {
            return Err(invalid("Wait for the image build to finish first."));
        }
        Ok(())
    }
}

fn check_profile(
    name: &ProviderName,
    settings: &ProviderSettings,
    providers: &ProviderSet,
    default: bool,
) -> Result<(), ApiError> {
    let valid = |text: &str| {
        !text.trim().is_empty() && text.trim() == text && text.len() <= 100 && !text.chars().any(char::is_control)
    };
    let label = settings.label.as_deref().unwrap_or(name.as_str());
    if !valid(label) {
        return Err(invalid("Choose a provider name of up to 100 bytes."));
    }
    if default && settings.project.is_some() {
        return Err(invalid("The hub default must be available to all projects."));
    }
    if settings.sizes.len() > 100
        || settings.sizes.iter().any(|(label, size)| !valid(label) || size.cpus == 0 || size.memory_mib == 0)
    {
        return Err(invalid("Enter a name and positive CPU and memory values for each size."));
    }
    if let Some(preset) = &settings.default_size
        && !settings.sizes.contains_key(preset)
    {
        return Err(invalid("Choose a saved size as the default."));
    }
    if settings.sizes != providers.settings(name).sizes
        && !providers.get(name).is_some_and(|p| p.capabilities().has(Feature::Sizes))
    {
        return Err(invalid("This provider does not offer custom machine sizes."));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use protocol::client::providers::EXTERNAL_TIMEOUT;

    use super::*;
    use crate::hub::stand_in_workers::hub_with_stand_in_workers;

    #[tokio::test]
    async fn a_check_follows_the_saved_key_through_a_label_change_but_not_removal() {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = hub_with_stand_in_workers(dir.path());
        let remote = asked.offer_second(&hub);
        hub.publish_providers().await;
        let name = ProviderName::from("second");
        let settings = ProviderSettings { label: Some("Build machines".into()), ..Default::default() };
        for (change, expected) in [
            (ProviderChange::Save { settings }, TestOutcome::Reachable),
            (ProviderChange::Remove, TestOutcome::Missing),
        ] {
            let rev = hub.provider_records.lock().await.iter().find(|p| p.name == name).unwrap().rev;
            let (arrived, resume) = remote.pause_environment();
            let check = hub.test_provider(&name, Instant::now() + EXTERNAL_TIMEOUT);
            let edit = async {
                arrived.await.unwrap();
                hub.change_provider(ChangeProvider { name: name.clone(), expected: Some(rev), change }).await.unwrap();
                resume.send(()).unwrap();
            };
            let (result, ()) =
                tokio::time::timeout(EXTERNAL_TIMEOUT, async { tokio::join!(check, edit) }).await.unwrap();
            assert_eq!(result.unwrap(), expected);
            let label = hub.test_provider(&"Build machines".into(), Instant::now() + EXTERNAL_TIMEOUT).await.unwrap();
            assert_eq!(label, TestOutcome::Missing);
        }
    }

    #[tokio::test]
    async fn a_replacement_with_the_same_key_cannot_inherit_a_success() {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = hub_with_stand_in_workers(dir.path());
        let old = asked.offer_second(&hub);
        let (arrived, resume) = old.pause_environment();
        let key = ProviderName::from("second");
        let check = hub.test_provider(&key, Instant::now() + EXTERNAL_TIMEOUT);
        let replace = async {
            arrived.await.unwrap();
            asked.offer_second(&hub).fail_lists(true);
            resume.send(()).unwrap();
        };
        let (result, ()) =
            tokio::time::timeout(EXTERNAL_TIMEOUT, async { tokio::join!(check, replace) }).await.unwrap();
        assert_eq!(result.unwrap(), TestOutcome::Missing);
        assert!(matches!(
            hub.test_provider(&key, Instant::now() + EXTERNAL_TIMEOUT).await,
            Err(ProbeError::Inventory(_))
        ));
    }
}
