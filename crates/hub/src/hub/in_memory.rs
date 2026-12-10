//! In-memory [`Hub`] construction for tests: RAM SQLite (`vfs=memdb`), in-memory cache/attachments/logins/bundles/
//! authorized clients, and stand-in host seams (`Gh`, `Ssh`, offline `ToolSignIn`, `PairingHost`), with zero disk IO
//! or unintended external network/subprocess calls.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use github::{Github, GithubConfig};
use parking_lot::Mutex;
use protocol::Build;
use protocol::client::HubStart;
use protocol::dialing::WorkerTicket;
use protocol::model::{AgentDescription, InstanceId, ProviderName, SshLogin};
use providers::{
    Capabilities, Feature, Instance, InstanceState, Provider, ProviderError, Size, WorkerBuilds, WorkerEnvironment,
    WorkerReach,
};
use tool_sign_in::{CLIENT_DOCUMENT, ToolSignIn};

use super::Hub;
use super::bundles::ArchiveBundles;
use super::coordinator::WorkerOpener;
use super::observations::Observations;
use super::parts::HubParts;
use super::updates::Updates;
use crate::attachment_files::AttachmentFiles;
use crate::browser_sessions::BrowserSessions;
use crate::cache_file::CacheFile;
use crate::clock::Clock;
use crate::gh::{Gh, GhStandIn};
use crate::github_cache::GithubCache;
use crate::github_logins::GithubLogins;
use crate::logins::Logins;
use crate::machine_environment::MachineEnvironment;
use crate::provider_set::ProviderSet;
use crate::remote::{AuthorizedClients, PairingHost, PairingStandIn};
use crate::ssh::Ssh;
use crate::store::{Store, StoreError};
use crate::timers::Timers;
use crate::tool_servers::ToolServers;
use crate::worker_dial::{EndpointPorts, WorkerDial};

/// Where an in-memory hub points GitHub calls when no stand-in server is configured, so any unexpected request fails
/// immediately without reaching the network.
const NO_GITHUB: &str = "http://127.0.0.1:9";

pub struct InMemoryHub {
    pub build: Build,
    pub clock: Clock,
    pub agents: Vec<AgentDescription>,
    pub start: HubStart,
    pub timers: Timers,
    pub provider: Option<Arc<dyn Provider>>,
    pub github: Option<GithubConfig>,
    pub gh: GhStandIn,
    pub ssh: SshLogin,
    pub pairing: PairingStandIn,
    pub tool_sign_in: Option<ToolSignIn>,
    pub worker_opener: Option<WorkerOpener>,
}

impl Default for InMemoryHub {
    fn default() -> Self {
        Self {
            build: Build::UNSTAMPED,
            clock: Clock::system(),
            agents: Vec::new(),
            start: HubStart::ByHand,
            timers: Timers::FOR_TESTS,
            provider: None,
            github: None,
            gh: GhStandIn::default(),
            ssh: SshLogin::NoKey,
            pairing: PairingStandIn::default(),
            tool_sign_in: None,
            worker_opener: None,
        }
    }
}

impl InMemoryHub {
    pub fn with_clock(clock: Clock) -> Self {
        Self { clock, ..Self::default() }
    }
}

impl Hub {
    /// Constructs a real [`Hub`] backed entirely by in-memory storage and stand-in host seams, with zero disk IO.
    pub fn in_memory(config: InMemoryHub) -> Result<Arc<Self>, StoreError> {
        let store = Arc::new(Store::in_memory(config.clock)?);
        let file = Arc::new(CacheFile::in_memory_alone());
        let started_at_ms = store.clock().now_ms();
        let observations = Arc::new(Observations::open(Arc::clone(&file), &store));
        let github_cache = Arc::new(GithubCache::open(file, store.clock().clone()));
        let github_logins =
            Arc::new(GithubLogins::in_memory(Arc::clone(&store), Arc::clone(&observations), started_at_ms));
        let unused = PathBuf::new();
        let provider = config.provider.unwrap_or_else(|| Arc::new(MemoryProvider::default()));
        let github_offline = config.github.is_none();
        let github = Github::new(config.github.unwrap_or_else(|| GithubConfig::at(NO_GITHUB.to_string())));
        let tool_sign_in = config.tool_sign_in.unwrap_or_else(|| ToolSignIn::offline(CLIENT_DOCUMENT));
        let dial = WorkerDial::new(&unused, dialing::Relays::None, EndpointPorts::PRODUCT, Arc::clone(&store));
        Ok(Arc::new(Self::from_parts(HubParts {
            build: config.build,
            logins: Arc::new(Logins::in_memory(Arc::clone(&store))),
            github_logins,
            tool_servers: Arc::new(ToolServers::in_memory(Arc::clone(&store))),
            tool_sign_in,
            browser: BrowserSessions::new(unused.clone(), None, config.timers.look_for_browser_builds_every),
            github,
            github_offline,
            gh: Gh::stand_in(config.gh),
            ssh: Ssh::stand_in(config.ssh),
            machine: MachineEnvironment::only(&[]),
            providers: ProviderSet::only(provider),
            agents: config.agents,
            updates: Updates::new(unused.clone()),
            github_cache,
            observations,
            attachment_files: AttachmentFiles::in_memory(),
            bundles: ArchiveBundles::in_memory(),
            worker_logs_dir: unused,
            start: config.start,
            timers: config.timers,
            started_at_ms,
            dial,
            authorized_clients: AuthorizedClients::in_memory(),
            pairing_host: PairingHost::StandIn(config.pairing),
            in_memory_workers: config.worker_opener,
            store,
        })))
    }
}

/// In-memory stand-in for the local provider so [`Hub::in_memory`] never reads or creates instance directories on disk
/// when clearing, starting, creating, or destroying workspace instances.
#[derive(Default)]
struct MemoryProvider {
    instances: Mutex<BTreeSet<InstanceId>>,
}

#[async_trait]
impl Provider for MemoryProvider {
    fn name(&self) -> &str {
        ProviderName::LOCAL
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities { targets: Vec::new(), features: vec![Feature::FilesystemSurvivesStop] }
    }

    async fn environment(&self) -> Result<WorkerEnvironment, ProviderError> {
        Ok(WorkerEnvironment::HUB_MACHINE)
    }

    fn starts_or_stops_within(&self) -> Duration {
        Duration::from_secs(5)
    }

    async fn create(
        &self,
        instance_id: &InstanceId,
        from: Option<&InstanceId>,
        _size: Option<Size>,
    ) -> Result<(), ProviderError> {
        if from.is_some() {
            return Err(ProviderError::Unsupported("make an instance from a base image"));
        }
        self.instances.lock().insert(instance_id.clone());
        Ok(())
    }

    fn workers_reach(&self) -> WorkerReach {
        WorkerReach::Command
    }

    async fn start(
        &self,
        instance_id: &InstanceId,
        _workers: &WorkerBuilds,
        _ticket: Option<&WorkerTicket>,
    ) -> Result<(), ProviderError> {
        self.instances.lock().insert(instance_id.clone());
        Ok(())
    }

    async fn end_worker(&self, _instance_id: &InstanceId) -> Result<(), ProviderError> {
        Ok(())
    }

    async fn kill_worker(&self, _instance_id: &InstanceId) -> Result<(), ProviderError> {
        Ok(())
    }

    async fn destroy(&self, instance_id: &InstanceId) -> Result<(), ProviderError> {
        self.instances.lock().remove(instance_id);
        Ok(())
    }

    async fn list(&self) -> Result<Vec<Instance>, ProviderError> {
        Ok(self
            .instances
            .lock()
            .iter()
            .cloned()
            .map(|instance_id| Instance { instance_id, state: InstanceState::Running, base_image: false })
            .collect())
    }

    async fn make_base_image(&self, _instance_id: &InstanceId) -> Result<(), ProviderError> {
        Err(ProviderError::Unsupported("make a base image"))
    }
}
