use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
#[cfg(test)]
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::{AtomicBool, AtomicU32};

use awake::Awake;
use feed::Feed;
use github::Github;
use hub_public::PublicAddress;
use parking_lot::Mutex;
use protocol::Build;
use protocol::client::HubStart;
use tokio::sync::{Mutex as AsyncMutex, Notify, watch};
use tool_sign_in::ToolSignIn;

use super::agents::{AgentOffer, ModelLists};
use super::bundles::ArchiveBundles;
use super::followers::Followers;
use super::observations::Observations;
use super::sessions::Sessions;
use super::terminals::Terminals;
use super::tool_servers::ToolSignIns;
use super::updates::Updates;
use super::{Hub, awake, changes_watch, feed, github_observed, github_reads, pull_requests};
use crate::attachment_files::AttachmentFiles;
use crate::browser_sessions::BrowserSessions;
use crate::gh::Gh;
use crate::github_cache::GithubCache;
use crate::github_logins::GithubLogins;
use crate::incoming::Incoming;
use crate::jobs::Jobs;
use crate::logins::Logins;
use crate::machine_environment::MachineEnvironment;
use crate::provider_set::ProviderSet;
use crate::remote::machine::MachineName;
use crate::remote::{AuthorizedClients, PairingHost, Remote};
use crate::ssh::Ssh;
use crate::store::Store;
use crate::timers::Timers;
use crate::tool_servers::ToolServers;

/// Every externally-backed subsystem handed into [`Hub::from_parts`], constructed for disk/OS by [`Hub::new`] or
/// strictly in memory by [`Hub::in_memory`].
pub(super) struct HubParts {
    pub(super) build: Build,
    pub(super) store: Arc<Store>,
    pub(super) telemetry: hub_telemetry::Store,
    pub(super) local_files: crate::local_storage::LocalFiles,
    pub(super) attachment_files: AttachmentFiles,
    pub(super) bundles: ArchiveBundles,
    pub(super) worker_logs_dir: Option<PathBuf>,
    pub(super) logins: Arc<Logins>,
    pub(super) github_logins: Arc<GithubLogins>,
    pub(super) tool_servers: Arc<ToolServers>,
    pub(super) tool_sign_in: ToolSignIn,
    pub(super) browser: BrowserSessions,
    pub(super) github: Github,
    pub(super) gh: Arc<dyn Gh>,
    pub(super) ssh: Arc<dyn Ssh>,
    pub(super) machine: MachineEnvironment,
    pub(super) machine_name: MachineName,
    pub(super) providers: ProviderSet,
    pub(super) agents: Vec<AgentOffer>,
    pub(super) updates: Updates,
    pub(super) github_cache: Arc<GithubCache>,
    pub(super) observations: Arc<Observations>,
    pub(super) start: HubStart,
    pub(super) timers: Timers,
    pub(super) started_at_ms: i64,
    pub(super) incoming: Incoming,
    pub(super) authorized_clients: AuthorizedClients,
    pub(super) pairing_host: Arc<dyn PairingHost>,
}

impl Hub {
    #[expect(clippy::too_many_lines, reason = "one struct literal initializing each field of Hub from HubParts")]
    pub(super) fn from_parts(parts: HubParts) -> Self {
        let sign_in = Arc::new(parts.tool_sign_in);
        Self {
            remote: Remote::new(),
            incoming: parts.incoming,
            authorized_clients: parts.authorized_clients,
            pairing_host: parts.pairing_host,
            build: parts.build,
            logins: parts.logins,
            github_logins: parts.github_logins,
            started_at_ms: parts.started_at_ms,
            tool_servers: parts.tool_servers,
            tool_sign_ins: ToolSignIns::new(Arc::clone(&sign_in)),
            plans: super::logins::Plans::new(sign_in),
            browser: parts.browser,
            github: parts.github,
            ssh: parts.ssh,
            gh: parts.gh,
            machine: parts.machine,
            machine_name: parts.machine_name,
            permission_check: None,
            client_attempts: crate::retries::Attempts::default(),
            chat_writes: crate::retries::Attempts::default(),
            worker_attempts: crate::retries::Attempts::default(),
            additions: super::project_add::Additions::default(),
            links: super::repo_links::Passes::default(),
            repositories_seen: super::repo_links::SeenLately::default(),
            observations: parts.observations,
            github_cache: parts.github_cache,
            line_reads: Jobs::new(),
            changes_watches: changes_watch::Watches::default(),
            store: parts.store,
            telemetry: parts.telemetry,
            local_files: parts.local_files,
            attachment_files: parts.attachment_files,
            bundles: parts.bundles,
            worker_logs_dir: parts.worker_logs_dir,
            start: parts.start,
            timers: parts.timers,
            providers: parking_lot::RwLock::new(Arc::new(parts.providers)),
            provider_changes: watch::Sender::new(()),
            provider_records: AsyncMutex::default(),
            agents: parts.agents,
            workers: Mutex::new(HashMap::new()),
            worker_v7: super::worker_v7::Links::default(),
            disconnected: super::Disconnected::default(),
            worker_gates: Mutex::new(HashMap::new()),
            base_image_gates: super::base_images::Gates::default(),
            base_image_ages: super::base_images::Ages::DEFAULT,
            child_gates: Mutex::new(HashMap::new()),
            ensuring_session: AsyncMutex::new(()),
            first_chats: Mutex::new(HashMap::new()),
            sessions: Mutex::new(Sessions::default()),
            setup_gates: Mutex::new(HashMap::new()),
            terminals: Terminals::default(),
            model_lists: ModelLists::default(),
            #[cfg(any(test, feature = "testing"))]
            preflight_stand_in: Mutex::new(None),
            updates: parts.updates,
            pull_requests: pull_requests::Reading::new(),
            follows_judged: AsyncMutex::new(()),
            followers: Followers::default(),
            github_reads_ended: github_observed::ReadsEnded::default(),
            github_forgotten: github_reads::Forgotten::default(),
            own_reads: Jobs::new(),
            sign_ins: Jobs::new(),
            github_checks_stopped: watch::Sender::new(false),
            awake: Arc::new(Awake::default()),
            allows_asked_in_full_access: AtomicBool::new(false),
            computer_on: AtomicBool::new(false),
            computers: super::computers::Computers::default(),
            codex_apps_on: AtomicBool::new(false),
            local_project_github: AtomicBool::new(false),
            public_address: Arc::new(PublicAddress::new(None)),
            configuring: Mutex::new(()),
            switch_changes: watch::Sender::new(()),
            feed: Feed::new(),
            shutdown: Notify::new(),
            // Leave room for several devices replacing a search before cancellation reaches the hub.
            palette_queue: tokio::sync::Semaphore::new(16),
            palette_scan: Arc::default(),
            client_commands: rrpc_runtime::ServerDrain::default(),
            shutting_down: AtomicBool::new(false),
            prompts_closed: tokio::sync::RwLock::new(false),
            restarting: AtomicBool::new(false),
            stopping: AtomicBool::new(false),
            activity: Mutex::default(),
            clients: AtomicU32::new(0),
            requests: AtomicU32::new(0),
            #[cfg(test)]
            restart_waits: AtomicUsize::new(0),
        }
    }
}
