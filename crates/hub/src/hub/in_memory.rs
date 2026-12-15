//! A [`Hub`] that keeps everything in memory: its database in SQLite's `memdb`, and its cache, attachments, logins,
//! bundles and authorized clients. It reads the disk only for a database it's given to start as a copy of, and uses it
//! only for a browser it's given, and reaches GitHub, tool servers, workers, `gh`, `ssh`, the model preflight and
//! pairing through what it's given.
//!
//! The product never starts one. Tests do, and those of the hub's clients connect to it with
//! [`serve_stream`](crate::serve_stream).

use std::path::PathBuf;
use std::sync::Arc;

use github::{Github, GithubConfig};
use protocol::Build;
use protocol::client::HubStart;
use protocol::model::AgentDescription;
use providers::Provider;
use tool_sign_in::ToolSignIn;

use super::Hub;
use super::agents::ModelPreflight;
use super::bundles::ArchiveBundles;
use super::observations::Observations;
use super::parts::HubParts;
use super::updates::{UpdateFeed, Updates};
use crate::attachment_files::{AttachmentFiles, AttachmentsInMemory};
use crate::browser_sessions::{BrowserSessions, HubChrome};
use crate::cache_file::CacheFile;
use crate::clock::Clock;
use crate::gh::Gh;
use crate::github_cache::GithubCache;
use crate::github_logins::GithubLogins;
use crate::login_files::SecretsInMemory;
use crate::logins::Logins;
use crate::machine_environment::MachineEnvironment;
use crate::provider_set::ProviderSet;
use crate::remote::{AuthorizedClients, ClientListInMemory, PairingHost};
use crate::ssh::Ssh;
use crate::store::{Store, StoreError};
use crate::timers::Timers;
use crate::tool_servers::ToolServers;
use crate::worker_dial::{InMemoryDial, WorkerDial};

pub struct InMemoryHub {
    pub build: Build,
    pub clock: Clock,
    /// What its database starts as a copy of, as [`Store::in_memory`] says.
    pub database: Option<PathBuf>,
    pub agents: Vec<AgentDescription>,
    pub start: HubStart,
    pub keeps_workers: bool,
    pub timers: Timers,
    pub provider: Arc<dyn Provider>,
    pub create_provider: Option<crate::provider_set::StandIn>,
    pub extra_providers: Vec<(Arc<dyn Provider>, Option<&'static str>)>,
    pub github: GithubConfig,
    pub gh: Arc<dyn Gh>,
    pub ssh: Arc<dyn Ssh>,
    pub model_preflight: Arc<dyn ModelPreflight>,
    pub pairing: Arc<dyn PairingHost>,
    pub tool_sign_in: ToolSignIn,
    /// `None` for a hub that runs no browser.
    pub browser: Option<HubChrome>,
    /// The update feed it reads, as a hub installed as a service does, so it's one that updates itself. Nothing starts
    /// its looks at it, so it's never offered a release, and never downloads one.
    pub update_feed: Option<UpdateFeed>,
    /// Where `provider` and `extra_providers` deliver the workers they start.
    pub dial: InMemoryDial,
    pub files: FilesInMemory,
}

/// What an in-memory hub keeps in place of its files on disk. Whoever starts the hub makes it and keeps a clone, to
/// read what the hub holds as it runs.
#[derive(Clone, Default)]
pub struct FilesInMemory {
    pub attachments: AttachmentsInMemory,
    pub account_secrets: SecretsInMemory,
    pub github_secrets: SecretsInMemory,
    pub tool_server_secrets: SecretsInMemory,
    pub client_list: ClientListInMemory,
}

impl Hub {
    pub async fn in_memory(config: InMemoryHub) -> Result<Arc<Self>, StoreError> {
        let store = Arc::new(Store::in_memory(config.clock, config.database.as_deref())?);
        let file = Arc::new(CacheFile::in_memory_alone());
        let started_at_ms = store.clock().now_ms();
        let observations = Arc::new(Observations::open(Arc::clone(&file), &store));
        let github_cache = Arc::new(GithubCache::open(file, store.clock().clone()));
        let FilesInMemory { attachments, account_secrets, github_secrets, tool_server_secrets, client_list } =
            config.files;
        let github_logins = Arc::new(GithubLogins::in_memory(
            Arc::clone(&store),
            Arc::clone(&observations),
            started_at_ms,
            github_secrets,
        ));
        let dial = Arc::new(WorkerDial::in_memory(Arc::clone(&store), config.dial));
        let mut names = vec![config.provider.name()];
        names.extend(config.extra_providers.iter().map(|(provider, _)| provider.name()));
        store.register_providers(&names)?;
        let hub = Arc::new(Self::from_parts(HubParts {
            build: config.build,
            logins: Arc::new(Logins::in_memory(Arc::clone(&store), account_secrets)),
            github_logins,
            tool_servers: Arc::new(ToolServers::in_memory(Arc::clone(&store), tool_server_secrets)),
            tool_sign_in: config.tool_sign_in,
            browser: BrowserSessions::new(config.browser, config.timers.look_for_browser_builds_every),
            github: Github::new(config.github),
            gh: config.gh,
            ssh: config.ssh,
            machine: MachineEnvironment::only(&[]),
            providers: {
                let mut providers = ProviderSet::from_providers(config.provider, config.extra_providers);
                providers.enable_edits(config.create_provider);
                providers
            },
            agents: config.agents,
            model_preflight: config.model_preflight,
            updates: Updates::new(),
            github_cache,
            observations,
            attachment_files: AttachmentFiles::in_memory(attachments),
            bundles: ArchiveBundles::in_memory(),
            worker_logs_dir: None,
            start: config.start,
            keeps_workers: config.keeps_workers,
            timers: config.timers,
            started_at_ms,
            dial,
            authorized_clients: AuthorizedClients::in_memory(client_list),
            pairing_host: config.pairing,
            store,
        }));
        if let Some(feed) = config.update_feed {
            hub.updates.read_from(feed, config.build.version(), PathBuf::new());
        }
        hub.publish_providers().await;
        Ok(hub)
    }
}
