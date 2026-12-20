use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use protocol::Build;
use protocol::client::{ApiError, ErrorCode, error_chain};
use protocol::model::{HubId, ProviderName, WorkerTarget};
use protocol::provider::machines::GithubCredentials;
use providers::{Provider, WorkerBuilds};
use serde::{Deserialize, Serialize};
use tokio::task::JoinSet;
use tracing::{error, info, warn};

use super::worker_builds::{WorkerEntry, with_checksums};
use crate::error::JsonProblem;
use crate::provider_link;
use crate::provider_link::{PROGRAM_GRACE, Program, ProgramProvider, ProviderCommand};
use crate::published_providers::PublishedProviders;
use crate::published_workers::PublishedWorkers;
use crate::store::{Store, StoreError};

pub(crate) type StandIn = Arc<dyn Fn(&str) -> Arc<dyn Provider> + Send + Sync>;

#[derive(Clone)]
pub(crate) struct ProviderSet {
    pub(super) stand_in: Option<StandIn>,
    pub(super) source: Option<Arc<Making>>,
    pub(super) profiles: std::collections::BTreeMap<ProviderName, protocol::model::ProviderSettings>,
    pub(crate) kinds: HashMap<ProviderName, String>,
    pub(super) by_name: HashMap<ProviderName, Arc<dyn Provider>>,
    pub(super) programs: Vec<Arc<ProgramProvider>>,
    pub(super) default: Result<ProviderName, String>,
    pub(super) workers: WorkerBuilds,
}

#[derive(Clone, Deserialize, Serialize, Default)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProviderConfiguration {
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub(crate) settings: std::collections::BTreeMap<ProviderName, protocol::model::ProviderSettings>,
    #[serde(default)]
    pub(crate) default: Option<ProviderName>,
    #[serde(default)]
    pub(crate) providers: Vec<Entry>,
    #[serde(default)]
    pub(crate) workers: Vec<WorkerEntry>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Entry {
    pub(crate) name: ProviderName,
    /// The published provider to run, by its name, which the hub fetches. An entry names this or a program.
    #[serde(default)]
    pub(crate) provider: Option<String>,
    /// The path of the program to run.
    #[serde(default)]
    pub(crate) program: Option<String>,
    #[serde(default)]
    pub(crate) args: Vec<String>,
    // Accept the retired setting on import. Only the provider can declare support now.
    #[serde(default, rename = "set_up_github", skip_serializing)]
    _legacy_github: Option<bool>,
}

impl Entry {
    pub(crate) fn microsandbox(name: ProviderName) -> Self {
        Self {
            name,
            provider: Some("microsandbox".into()),
            program: None,
            args: vec!["serve".into()],
            _legacy_github: None,
        }
    }

    fn kind(&self) -> Option<String> {
        let kind = self.provider.clone().or_else(|| {
            let stem = Path::new(self.program.as_ref()?).file_stem()?.to_str()?;
            Some(stem.trim_start_matches("roundhouse-provider-").to_owned())
        })?;
        // A program imported from another platform can still have a directory in its stem.
        (!kind.contains(['/', '\\']) && !kind.contains(char::is_control)).then_some(kind)
    }

    /// The provider it names, whose program starts when first needed. `None` for an entry that names both a published
    /// provider and a program, or neither.
    pub(super) fn made(&self, making: &Making) -> Option<ProgramProvider> {
        let program = match (&self.provider, &self.program) {
            (Some(name), None) => Program::Published { name: name.clone(), providers: making.providers.clone() },
            (None, Some(path)) => Program::At(path.clone()),
            (Some(_), Some(_)) | (None, None) => return None,
        };
        let command = ProviderCommand { program, args: self.args.clone() };
        let open = provider_link::process(command, making.protocol, making.environment.clone());
        let (name, hub_id, workers) = (self.name.to_string(), making.hub_id.clone(), making.workers.clone());
        Some(ProgramProvider::new(name, hub_id, making.build, making.provider_hello_within, open, workers))
    }
}

/// What a hub's providers are made with.
pub(crate) struct Making {
    pub hub_id: HubId,
    pub build: Build,
    pub protocol: provider_link::Protocol,
    pub provider_hello_within: Duration,
    pub environment: process::Environment,
    pub workers: Arc<PublishedWorkers>,
    pub providers: Arc<PublishedProviders>,
}

impl ProviderSet {
    pub(crate) fn only(provider: Arc<dyn Provider>) -> Self {
        Self::from_providers(provider, Vec::new())
    }

    pub(crate) fn from_providers(
        default_provider: Arc<dyn Provider>,
        extras: Vec<(Arc<dyn Provider>, Option<&str>)>,
    ) -> Self {
        let default = ProviderName::from(default_provider.name());
        let mut by_name = HashMap::from([(default.clone(), default_provider)]);
        let mut kinds = HashMap::new();
        if default.is_local() {
            kinds.insert(default.clone(), "local".to_owned());
        }
        for (provider, kind) in extras {
            let name = ProviderName::from(provider.name());
            if let Some(kind) = kind {
                kinds.insert(name.clone(), kind.to_owned());
            }
            by_name.insert(name, provider);
        }
        Self {
            stand_in: None,
            source: None,
            profiles: std::collections::BTreeMap::default(),
            kinds,
            by_name,
            programs: Vec::new(),
            default: Ok(default),
            workers: WorkerBuilds::default(),
        }
    }

    pub(crate) fn enable_edits(&mut self, stand_in: Option<StandIn>) {
        self.stand_in = stand_in;
    }

    /// The worker builds for other machines, so the worker on an instance is the hub's build. The local provider runs
    /// the hub's own executable, so it takes none.
    pub(crate) fn workers(&self) -> &WorkerBuilds {
        &self.workers
    }

    pub(crate) fn leaves_github_to_machine(&self, name: &ProviderName) -> bool {
        self.get(name).is_none_or(|provider| !provider.capabilities().has(protocol::provider::Feature::ProjectGithub))
    }

    pub(crate) fn github_credentials(&self, name: &ProviderName) -> Option<GithubCredentials> {
        let provider = self.by_name.get(name)?;
        if let Some(program) = self.program(name) {
            return program.github_credentials();
        }
        if name.is_local() {
            return Some(GithubCredentials::Machine);
        }
        provider.capabilities().has(providers::Feature::ProjectGithub).then_some(GithubCredentials::Supplied)
    }

    pub(crate) fn configured(&self) -> impl Iterator<Item = (&ProviderName, bool, &dyn Provider)> {
        self.by_name.iter().map(|(name, provider)| (name, self.default.as_ref().ok() == Some(name), provider.as_ref()))
    }

    pub(crate) fn program(&self, name: &ProviderName) -> Option<&Arc<ProgramProvider>> {
        self.programs.iter().find(|program| program.name() == name.as_str())
    }

    pub(crate) fn get(&self, name: &ProviderName) -> Option<Arc<dyn Provider>> {
        self.by_name.get(name).cloned()
    }

    pub(crate) fn for_new_workspace(&self) -> Result<(&ProviderName, Arc<dyn Provider>), ApiError> {
        let unavailable = |why: String| ApiError::new(ErrorCode::Unavailable, why);
        let name = self.default.as_ref().map_err(|why| unavailable(why.clone()))?;
        let provider = self.get(name).ok_or_else(|| unavailable(format!("provider {name} isn't set up")))?;
        Ok((name, provider))
    }

    /// Read the old file only until its first successful import. A bad file leaves Local
    /// usable, but prevents new workspaces from silently starting on a different provider.
    pub(crate) fn load(
        local: Arc<dyn Provider>,
        file: &Path,
        making: Making,
        store: &Store,
    ) -> Result<Self, StoreError> {
        let mut set = Self::only(local);
        let config = if let Some(saved) = store.provider_configuration()? {
            saved
        } else {
            let read = match std::fs::read(file) {
                Ok(bytes) => {
                    serde_json::from_slice(&bytes).map_err(|e| format!("it didn't parse: {}", JsonProblem::from(e)))
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(ProviderConfiguration::default()),
                Err(e) => Err(format!("it couldn't be read: {e}")),
            };
            let mut config = match read {
                Ok(config) => config,
                Err(why) => {
                    error!(
                        name: "provider.unconfigured",
                        file = %file.display(),
                        error = why,
                        "The providers aren't set up, so no new workspace can be made"
                    );
                    set.default = Err(format!("{} names the providers, and {why}", file.display()));
                    return Ok(set);
                }
            };
            // Connections added by early builds omitted the subcommand for the published provider.
            for entry in &mut config.providers {
                if entry.provider.as_deref() == Some("microsandbox") && entry.args.is_empty() {
                    entry.args.push("serve".into());
                }
            }
            store.import_providers(&config)?;
            config
        };
        set.configure(config, &making);
        set.source = Some(Arc::new(making));
        Ok(set)
    }

    fn configure(&mut self, parsed: ProviderConfiguration, making: &Making) {
        self.profiles = parsed.settings;
        self.workers.files = with_checksums(parsed.workers);
        for entry in parsed.providers {
            if self.by_name.contains_key(&entry.name) {
                error!(
                    name: "provider.name_taken",
                    provider = %entry.name,
                    "Leaving out a second provider of the same name"
                );
                continue;
            }
            let Some(provider) = entry.made(making) else {
                error!(
                    name: "provider.names_no_program",
                    provider = %entry.name,
                    "Leaving out a provider whose entry should name either a published provider or a program"
                );
                continue;
            };
            if let Some(kind) = entry.kind() {
                self.kinds.insert(entry.name.clone(), kind);
            }
            self.add(entry.name, Arc::new(provider));
        }
        if let Some(default) = parsed.default {
            if !self.by_name.contains_key(&default) {
                error!(
                    name: "provider.default_missing",
                    provider = %default,
                    "New workspaces go to a provider that isn't set up, so none can be made"
                );
            }
            self.default = Ok(default);
        }
        info!(name: "provider.default_set", default = ?self.default, "New workspaces go to this provider");
    }

    pub(crate) fn add(&mut self, name: ProviderName, provider: Arc<ProgramProvider>) {
        self.by_name.insert(name, provider.clone());
        self.programs.push(provider);
    }

    /// The kinds of machine the providers make. Each says which in its hello, so this has every provider say one. A
    /// provider that doesn't answer counts for what it last said, which is nothing if it never has, since it can
    /// start no machine either.
    pub(crate) async fn machine_targets(&self) -> Vec<WorkerTarget> {
        self.say_hello().await;
        let mut targets = Vec::new();
        for target in self.programs.iter().flat_map(|provider| provider.capabilities().targets) {
            if !targets.contains(&target) {
                targets.push(target);
            }
        }
        targets
    }

    /// Says hello to every provider, so a problem with one is logged before anything needs it.
    pub(crate) async fn say_hello(&self) {
        let mut hellos = JoinSet::new();
        for provider in &self.programs {
            let provider = provider.clone();
            hellos.spawn(async move {
                if let Err(e) = provider.say_hello().await {
                    warn!(
                        name: "provider.no_hello",
                        provider = provider.name(),
                        error = error_chain(&e),
                        "A provider's program didn't say hello"
                    );
                }
            });
        }
        hellos.join_all().await;
    }

    pub(crate) async fn shut_down(&self) {
        let mut ending = JoinSet::new();
        for provider in &self.programs {
            let provider = provider.clone();
            ending.spawn(async move { provider.shut_down(PROGRAM_GRACE).await });
        }
        ending.join_all().await;
    }
}

#[cfg(test)]
mod tests {
    use super::Entry;

    #[test]
    fn the_provider_kind_never_displays_an_imported_directory_or_control_characters() {
        let kind = |program: &str| {
            let entry: Entry = serde_json::from_value(serde_json::json!({"name":"lab","program":program})).unwrap();
            entry.kind()
        };
        assert_eq!(kind("/private/roundhouse-provider-studio").as_deref(), Some("studio"));
        assert_eq!(kind(r"C:\private\roundhouse-provider-studio.exe").as_deref(), cfg!(windows).then_some("studio"));
        assert_eq!(kind("studio\nlab"), None);
    }
}
