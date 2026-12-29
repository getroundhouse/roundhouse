//! A [`Hub`] with in-memory files, cache and integrations. Tests give it an in-memory store or reopen one on
//! disk to exercise a restart. Its clients connect through [`serve_stream`](crate::serve_stream).

use std::path::PathBuf;
use std::sync::Arc;

use connection_iroh::RelayMode;
use github::{Github, GithubConfig};
use protocol::Build;
use protocol::client::HubStart;
#[cfg(feature = "testing")]
use protocol::client::roundhouse_link::{PublicAddressStanding, TurningOnStep};
#[cfg(feature = "testing")]
use protocol::client::system_permissions::SystemPermissions;
use providers::Provider;
use tool_sign_in::ToolSignIn;

use super::Hub;
use super::agents::AgentOffer;
use super::bundles::ArchiveBundles;
use super::observations::Observations;
use super::parts::HubParts;
use super::updates::{UpdateFeed, Updates};
use crate::attachment_files::{AttachmentFiles, AttachmentsInMemory};
use crate::browser_sessions::{BrowserSessions, HubChrome};
use crate::cache_file::CacheFile;
use crate::gh::Gh;
use crate::github_cache::GithubCache;
use crate::github_logins::GithubLogins;
use crate::incoming::{InMemoryDial, Incoming};
use crate::login_files::SecretsInMemory;
use crate::logins::Logins;
use crate::machine_environment::MachineEnvironment;
use crate::provider_set::ProviderSet;
use crate::remote::machine::MachineName;
use crate::remote::{AuthorizedClients, ClientListInMemory, PairingHost};
use crate::ssh::Ssh;
use crate::store::{Store, StoreError};
use crate::timers::Timers;
use crate::tool_servers::ToolServers;

pub struct InMemoryHub {
    pub build: Build,
    pub store: Store,
    pub agents: Vec<AgentOffer>,
    pub start: HubStart,
    pub timers: Timers,
    pub provider: Arc<dyn Provider>,
    pub create_provider: Option<crate::provider_set::StandIn>,
    pub extra_providers: Vec<(Arc<dyn Provider>, Option<&'static str>)>,
    pub github: GithubConfig,
    pub gh: Arc<dyn Gh>,
    pub ssh: Arc<dyn Ssh>,
    pub pairing: Arc<dyn PairingHost>,
    pub tool_sign_in: ToolSignIn,
    /// `None` for a hub that runs no browser.
    pub browser: Option<HubChrome>,
    /// Service tests supply a feed and an isolated directory for downloads.
    pub update_feed: Option<(UpdateFeed, PathBuf)>,
    /// Where `provider` and `extra_providers` deliver the workers they start.
    pub dial: InMemoryDial,
    pub files: FilesInMemory,
    /// False for a hub on relays Roundhouse doesn't run, which can't have a public address.
    pub on_roundhouses_relays: bool,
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
    #[cfg(any(test, feature = "testing"))]
    pub fn hold_request(self: &Arc<Self>) -> impl Drop + use<> {
        super::Counted::request(self)
    }

    /// As the hub's entrance would, which an in-memory hub doesn't have.
    #[cfg(feature = "testing")]
    pub fn say_of_public_address(&self, standing: PublicAddressStanding, trying: bool) {
        self.public_address.say(standing);
        self.public_address.say_trying(trying);
    }

    /// As a check on a Mac would find, which an in-memory hub doesn't run.
    #[cfg(feature = "testing")]
    pub fn say_of_system_permissions(&self, permissions: Option<SystemPermissions>) {
        self.system_permissions.say(permissions);
    }

    #[cfg(feature = "testing")]
    pub fn say_public_address_waits_for(&self, step: TurningOnStep) {
        self.public_address.say_step(step);
    }

    pub async fn in_memory(config: InMemoryHub) -> Result<Arc<Self>, StoreError> {
        config.store.local_defaults(std::path::Path::new("/Users/ada/roundhouse/workspaces"))?;
        let store = Arc::new(config.store);
        let file = Arc::new(CacheFile::in_memory_alone());
        let started_at_ms = store.clock().now_ms();
        let observations = Arc::new(Observations::open(Arc::clone(&file), &store));
        let github_cache = Arc::new(GithubCache::open(file, store.clock().clone()));
        let github_logins = Arc::new(GithubLogins::in_memory(
            Arc::clone(&store),
            Arc::clone(&observations),
            started_at_ms,
            config.files.github_secrets,
        ));
        let incoming = Incoming::in_memory(Arc::clone(&store), &config.dial);
        let mut names = vec![config.provider.name()];
        names.extend(config.extra_providers.iter().map(|(provider, _)| provider.name()));
        store.register_providers(&names)?;
        let mut providers = ProviderSet::from_providers(config.provider, config.extra_providers);
        providers.enable_edits(config.create_provider);
        let relays = config.on_roundhouses_relays.then_some(RelayMode::Disabled);
        let parts = HubParts {
            telemetry: hub_telemetry::Store::default(),
            build: config.build,
            logins: Arc::new(Logins::in_memory(Arc::clone(&store), config.files.account_secrets)),
            github_logins,
            tool_servers: Arc::new(ToolServers::in_memory(Arc::clone(&store), config.files.tool_server_secrets)),
            tool_sign_in: config.tool_sign_in,
            browser: BrowserSessions::new(config.browser, config.timers.look_for_browser_builds_every),
            github: Github::new(config.github),
            gh: config.gh,
            ssh: config.ssh,
            machine: MachineEnvironment::only(&[]),
            machine_name: MachineName::MadeUp("Ada’s MacBook Pro"),
            providers,
            agents: config.agents,
            updates: Updates::new(),
            github_cache,
            observations,
            local_files: crate::local_storage::LocalFiles::InMemory,
            attachment_files: AttachmentFiles::in_memory(config.files.attachments),
            bundles: ArchiveBundles::in_memory(),
            worker_logs_dir: None,
            start: config.start,
            timers: config.timers,
            started_at_ms,
            incoming,
            authorized_clients: AuthorizedClients::in_memory(config.files.client_list),
            pairing_host: config.pairing,
            store,
        };
        let hub = Arc::new(Self::from_parts(parts).reached_through(relays, None));
        config.dial.reaches(&hub);
        if let Some((feed, builds)) = config.update_feed {
            hub.updates.read_from(feed, config.build.version(), builds);
            hub.updates.configure(&hub.store.preferences()?);
        }
        hub.publish_providers().await;
        Ok(hub)
    }
}
