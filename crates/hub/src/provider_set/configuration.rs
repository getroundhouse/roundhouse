use std::collections::{BTreeSet, HashMap};
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use protocol::Build;
use protocol::client::{ApiError, ErrorCode, error_chain};
use protocol::model::{HubId, ProviderName, WorkerTarget};
use providers::{Provider, WorkerBuilds};
use serde::Deserialize;
use tokio::task::JoinSet;
use tracing::{error, info, warn};

use super::worker_builds::{WorkerEntry, with_checksums};
use crate::error::JsonProblem;
use crate::machine_environment::MachineEnvironment;
use crate::provider_link;
use crate::provider_link::{PROGRAM_GRACE, Program, ProgramProvider, ProviderCommand};
use crate::published_providers::PublishedProviders;
use crate::published_workers::PublishedWorkers;

pub(crate) struct ProviderSet {
    pub(crate) kinds: HashMap<ProviderName, String>,
    pub(super) by_name: HashMap<ProviderName, Arc<dyn Provider>>,
    pub(super) programs: Vec<Arc<ProgramProvider>>,
    pub(super) default: Result<ProviderName, String>,
    pub(super) left_to_machine: BTreeSet<ProviderName>,
    pub(super) workers: WorkerBuilds,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProvidersFile {
    #[serde(default)]
    pub(super) default: Option<ProviderName>,
    #[serde(default)]
    pub(super) providers: Vec<Entry>,
    #[serde(default)]
    pub(super) workers: Vec<WorkerEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    pub(super) name: ProviderName,
    /// The published provider to run, by its name, which the hub fetches. An entry names this or a program.
    #[serde(default)]
    pub(super) provider: Option<String>,
    /// The path of the program to run.
    #[serde(default)]
    pub(super) program: Option<String>,
    #[serde(default)]
    pub(super) args: Vec<String>,
    /// On unless the entry says otherwise, since a machine made for a workspace rarely has a login for GitHub.
    #[serde(default = "sets_up_github")]
    pub(super) set_up_github: bool,
}

fn sets_up_github() -> bool {
    true
}

impl Entry {
    fn kind(&self) -> Option<String> {
        self.provider.clone().or_else(|| {
            let stem = Path::new(self.program.as_ref()?).file_stem()?.to_str()?;
            Some(stem.trim_start_matches("roundhouse-provider-").to_owned())
        })
    }

    /// The provider it names, whose program starts when first needed. `None` for an entry that names both a published
    /// provider and a program, or neither.
    fn made(&self, making: &Making<'_>) -> Option<ProgramProvider> {
        let program = match (&self.provider, &self.program) {
            (Some(name), None) => Program::Published { name: name.clone(), providers: Arc::clone(making.providers) },
            (None, Some(path)) => Program::At(path.clone()),
            (Some(_), Some(_)) | (None, None) => return None,
        };
        let open = provider_link::process(ProviderCommand { program, args: self.args.clone() }, making.machine.clone());
        let (name, hub_id, workers) = (self.name.to_string(), making.hub_id.clone(), Arc::clone(making.workers));
        Some(ProgramProvider::new(name, hub_id, making.build, making.provider_hello_within, open, workers))
    }
}

/// What a hub's providers are made with.
pub(crate) struct Making<'a> {
    pub hub_id: &'a HubId,
    pub build: Build,
    pub provider_hello_within: Duration,
    pub machine: &'a MachineEnvironment,
    pub workers: &'a Arc<PublishedWorkers>,
    pub providers: &'a Arc<PublishedProviders>,
}

impl ProviderSet {
    pub(crate) fn only(provider: Arc<dyn Provider>) -> Self {
        Self::from_providers(provider, Vec::new())
    }

    pub(crate) fn from_providers(default_provider: Arc<dyn Provider>, extras: Vec<Arc<dyn Provider>>) -> Self {
        let default = ProviderName::from(default_provider.name());
        let mut by_name = HashMap::from([(default.clone(), default_provider)]);
        for provider in extras {
            by_name.insert(ProviderName::from(provider.name()), provider);
        }
        Self {
            kinds: HashMap::new(),
            by_name,
            programs: Vec::new(),
            default: Ok(default),
            left_to_machine: BTreeSet::new(),
            workers: WorkerBuilds::default(),
        }
    }

    /// The worker builds for other machines, so the worker on an instance is the hub's build. The local provider runs
    /// the hub's own executable, so it takes none.
    pub(crate) fn workers(&self) -> &WorkerBuilds {
        &self.workers
    }

    /// Whether `name` leaves GitHub to its machine, as the local provider does, whose machine is the person's
    /// computer, and one whose entry says `"set_up_github": false`. Its workers are given no GitHub account, and git
    /// and `gh` there are as the machine has them.
    pub(crate) fn leaves_github_to_machine(&self, name: &ProviderName) -> bool {
        self.left_to_machine.contains(name)
    }

    pub(crate) fn left_to_machine(&self) -> Vec<ProviderName> {
        self.left_to_machine.iter().cloned().collect()
    }

    pub(crate) fn set_up_github(&self) -> Vec<ProviderName> {
        let mut set_up: Vec<_> =
            self.by_name.keys().filter(|name| !self.leaves_github_to_machine(name)).cloned().collect();
        set_up.sort();
        set_up
    }

    pub(crate) fn configured(&self) -> impl Iterator<Item = (&ProviderName, bool, &dyn Provider)> {
        self.by_name.iter().map(|(name, provider)| (name, self.default.as_ref().ok() == Some(name), provider.as_ref()))
    }

    pub(crate) fn program(&self, name: &ProviderName) -> Option<&ProgramProvider> {
        self.programs.iter().find(|program| program.name() == name.as_str()).map(Arc::as_ref)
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

    /// A file that can't be read or parsed leaves only `local` and no provider for new workspaces, so they fail with
    /// why rather than quietly go somewhere else.
    pub(crate) fn load(local: Arc<dyn Provider>, file: &Path, making: &Making<'_>) -> Self {
        let local_name = ProviderName::from(local.name());
        let mut set = Self::only(local);
        set.left_to_machine.insert(local_name);
        let parsed = match std::fs::read(file) {
            Ok(bytes) => serde_json::from_slice::<ProvidersFile>(&bytes)
                .map_err(|e| format!("it didn't parse: {}", JsonProblem::from(e))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return set,
            Err(e) => Err(format!("it couldn't be read: {e}")),
        };
        let parsed = match parsed {
            Ok(parsed) => parsed,
            Err(why) => {
                error!(
                    name: "provider.unconfigured",
                    file = %file.display(),
                    error = why,
                    "The providers aren't set up, so no new workspace can be made"
                );
                set.default = Err(format!("{} names the providers, and {why}", file.display()));
                return set;
            }
        };
        set.workers.files = with_checksums(parsed.workers);
        for entry in parsed.providers {
            if set.by_name.contains_key(&entry.name) {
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
            if !entry.set_up_github {
                set.left_to_machine.insert(entry.name.clone());
            }
            if let Some(kind) = entry.kind() {
                set.kinds.insert(entry.name.clone(), kind);
            }
            set.add(entry.name, Arc::new(provider));
        }
        if let Some(default) = parsed.default {
            if !set.by_name.contains_key(&default) {
                error!(
                    name: "provider.default_missing",
                    provider = %default,
                    "New workspaces go to a provider that isn't set up, so none can be made"
                );
            }
            set.default = Ok(default);
        }
        info!(name: "provider.default_set", default = ?set.default, "New workspaces go to this provider");
        set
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
