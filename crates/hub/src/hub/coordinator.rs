use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
#[cfg(test)]
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use awake::Awake;
use feed::Feed;
use github::Github;
use parking_lot::Mutex;
use protocol::Build;
use protocol::client::{ApiError, ErrorCode, HubStart, HubStatus};
use protocol::model::{
    AgentKind, ClientRequestId, GithubSignInId, Level, ProviderName, Records, SessionId, Workspace, WorkspaceId,
};
use providers::Provider;
use sessions::Sessions;
use setup::SetupGate;
use tokio::sync::{Mutex as AsyncMutex, Notify, Semaphore, watch};
use tool_sign_in::{CLIENT_DOCUMENT, ToolSignIn};
use tracing::{Span, warn};

use super::agents::{AgentOffer, ModelLists};
use super::bundles::ArchiveBundles;
use super::followers::Followers;
use super::observations::{self, Observations};
use super::parts::HubParts;
use super::terminals::Terminals;
use super::tool_servers::ToolSignIns;
use super::updates::Updates;
use super::{HubDirs, awake, changes_watch, feed, github_observed, github_reads, pull_requests, sessions, setup};
use crate::attachment_files::AttachmentFiles;
use crate::browser_sessions::BrowserSessions;
use crate::cache_file::CacheFile;
use crate::clock::Clock;
use crate::error::internal;
use crate::gh::{Gh, GhProgram};
use crate::github_cache::{self, GithubCache};
use crate::github_logins::GithubLogins;
use crate::incoming::{Endpoints, Incoming};
use crate::jobs::Jobs;
use crate::logins::Logins;
use crate::machine_environment::MachineEnvironment;
use crate::provider_set::ProviderSet;
use crate::remote::machine::MachineName;
use crate::remote::{AuthorizedClients, PairingHost, ThisMachine};
use crate::session::{Item, LiveSession, Starting};
use crate::ssh::{Ssh, SshProgram};
use crate::store::{MadeByRequest, Store, StoreError};
use crate::timers::Timers;
use crate::tool_servers::ToolServers;
use crate::versions;
use crate::worker_link::WorkerLink;

pub struct Hub {
    pub(super) build: Build,
    pub(super) store: Arc<Store>,
    pub(crate) telemetry: hub_telemetry::Store,
    pub(crate) local_files: crate::local_storage::LocalFiles,
    pub(super) attachment_files: AttachmentFiles,
    pub(super) bundles: ArchiveBundles,
    /// Where what each worker writes to stderr is kept, whichever provider runs it. `None` for a hub that keeps no
    /// files, whose workers write to its own stderr.
    pub(super) worker_logs_dir: Option<PathBuf>,
    pub(super) logins: Arc<Logins>,
    pub(super) github_logins: Arc<GithubLogins>,
    pub(super) tool_servers: Arc<ToolServers>,
    pub(super) tool_sign_ins: ToolSignIns,
    pub(super) plans: super::logins::Plans,
    pub(crate) browser: BrowserSessions,
    pub(super) github: Github,
    pub(super) gh: Arc<dyn Gh>,
    pub(super) ssh: Arc<dyn Ssh>,
    pub(crate) machine: MachineEnvironment,
    pub(super) machine_name: MachineName,
    pub(crate) client_attempts: crate::retries::Attempts<protocol::client::ClientResponse>,
    pub(super) chat_writes: crate::retries::Attempts<crate::store::operations::Saved>,
    pub(super) worker_attempts: crate::retries::Attempts<protocol::worker::AskReply>,
    pub(super) additions: super::project_add::Additions,
    pub(super) links: super::repo_links::Passes,
    pub(super) repositories_seen: super::repo_links::SeenLately,
    pub(super) providers: parking_lot::RwLock<Arc<ProviderSet>>,
    pub(super) provider_changes: watch::Sender<()>,
    pub(super) provider_records: AsyncMutex<Vec<protocol::model::ConfiguredProvider>>,
    pub(super) agents: Vec<AgentOffer>,
    pub(super) workers: Mutex<HashMap<WorkspaceId, Arc<WorkerLink>>>,
    pub(super) worker_v7: super::worker_v7::Links,
    pub(crate) disconnected: super::Disconnected,
    /// Held while a workspace's worker starts or is cleaned up, so an instance never has two. One per workspace, so a
    /// stuck worker holds up no other. Its `bool` is whether nothing but the workspace's worker in [`Hub::workers`]
    /// can be on the instance, so a start or stop dropped partway leaves the next start to clear it.
    pub(super) worker_gates: Mutex<HashMap<WorkspaceId, Arc<AsyncMutex<bool>>>>,
    pub(super) base_image_gates: super::base_images::Gates,
    pub(super) base_image_ages: super::base_images::Ages,
    /// Held to read while one of a workspace's other worktrees is made, and to write while one is removed, their
    /// records are settled or the workspace is archived, so nothing is removed or forgotten as it's made, which would
    /// leave it there unrecorded.
    pub(super) child_gates: Mutex<HashMap<WorkspaceId, Arc<tokio::sync::RwLock<()>>>>,
    pub(super) ensuring_session: AsyncMutex<()>,
    /// The agent whose chat each workspace being made is for, so a first chat asked for meanwhile, such as by a client
    /// showing the workspace once it's ready, is the one chosen.
    pub(super) first_chats: Mutex<HashMap<WorkspaceId, AgentKind>>,
    pub(super) sessions: Mutex<Sessions>,
    /// Workspaces whose setup is running. Removed as it finishes, which also wakes anyone waiting.
    pub(super) setup_gates: Mutex<HashMap<WorkspaceId, SetupGate>>,
    pub(super) terminals: Terminals,
    pub(super) model_lists: ModelLists,
    #[cfg(any(test, feature = "testing"))]
    pub(super) preflight_stand_in: Mutex<Option<super::agents::PreflightStandIn>>,
    pub(crate) updates: Updates,
    pub(super) pull_requests: pull_requests::Reading,
    pub(super) follows_judged: AsyncMutex<()>,
    pub(super) github_cache: Arc<GithubCache>,
    pub(super) observations: Arc<Observations>,
    pub(super) line_reads: Jobs<WorkspaceId>,
    pub(super) changes_watches: changes_watch::Watches,
    pub(super) followers: Followers,
    pub(super) github_reads_ended: github_observed::ReadsEnded,
    pub(super) github_forgotten: github_reads::Forgotten,
    pub(super) own_reads: Jobs<pull_requests::ReadsAs>,
    pub(super) sign_ins: Jobs<GithubSignInId>,
    /// Set as the hub stops, so no check, and no renewal, starts after.
    pub(super) github_checks_stopped: watch::Sender<bool>,
    pub(super) awake: Arc<Awake>,
    pub(super) allows_asked_in_full_access: AtomicBool,
    /// As the settings say, which a chat's worker asks before each use of an app.
    pub(super) computer_on: AtomicBool,
    pub(super) codex_apps_on: AtomicBool,
    pub(super) local_project_github: AtomicBool,
    pub(super) configuring: Mutex<()>,
    pub(crate) switch_changes: watch::Sender<()>,
    pub(super) feed: Feed,
    pub(super) start: HubStart,
    pub(crate) timers: Timers,
    pub(super) started_at_ms: i64,
    pub(crate) shutdown: Notify,
    // The palette shares one SQLite finder across clients. Wait asynchronously before occupying a blocking thread.
    pub(crate) palette_queue: Semaphore,
    pub(crate) palette_scan: Arc<AsyncMutex<()>>,
    pub(crate) client_commands: rrpc_runtime::ServerDrain,
    pub(super) shutting_down: AtomicBool,
    pub(super) prompts_closed: tokio::sync::RwLock<bool>,
    /// Asked to restart, which leaves its workers running for the next hub, rather than to stop.
    pub(super) restarting: AtomicBool,
    /// Asked to stop, which stops its workers and their agents, even once it was asked to restart.
    pub(super) stopping: AtomicBool,
    pub(crate) remote: crate::remote::Remote,
    pub(crate) incoming: Incoming,
    pub(super) authorized_clients: AuthorizedClients,
    pub(super) pairing_host: Arc<dyn PairingHost>,
    pub(super) activity: Mutex<super::activity::Activity>,
    pub(crate) clients: AtomicU32,
    pub(crate) requests: AtomicU32,
    #[cfg(test)]
    pub(crate) restart_waits: AtomicUsize,
}

impl Hub {
    #[expect(
        clippy::too_many_arguments,
        reason = "each is a part of the hub made apart from it, handed over once, by `run` or a test's hub"
    )]
    pub(crate) fn new(
        build: Build,
        store: Arc<Store>,
        dirs: HubDirs,
        endpoints: &Arc<Endpoints>,
        providers: ProviderSet,
        github: Github,
        machine: MachineEnvironment,
        agents: Vec<AgentOffer>,
        start: HubStart,
        timers: &Timers,
    ) -> Self {
        let file = Arc::new(CacheFile::open(&dirs.cache_file, &[&github_cache::PART, &observations::PART]));
        let started_at_ms = store.clock().now_ms();
        let observations = Arc::new(Observations::open(Arc::clone(&file), &store));
        let github_cache = Arc::new(GithubCache::open(file, store.clock().clone()));
        let github_logins =
            Arc::new(GithubLogins::new(Arc::clone(&store), Arc::clone(&observations), &dirs.data, started_at_ms));
        let incoming = Incoming::Network(Arc::clone(endpoints));
        let authorized_clients = AuthorizedClients::on_disk(dirs.client_list);
        Self::from_parts(HubParts {
            telemetry: hub_telemetry::Store::in_dir(&dirs.data),
            build,
            logins: Arc::new(Logins::new(Arc::clone(&store), &dirs.data)),
            github_logins,
            tool_servers: Arc::new(ToolServers::new(Arc::clone(&store), &dirs.data)),
            tool_sign_in: ToolSignIn::new(CLIENT_DOCUMENT),
            browser: BrowserSessions::new(dirs.browser, timers.look_for_browser_builds_every),
            github,
            gh: Arc::new(GhProgram::new(machine.clone(), dirs.data)),
            ssh: Arc::new(SshProgram::new(machine.clone())),
            machine,
            machine_name: MachineName::FromOs,
            providers,
            agents,
            updates: Updates::new(),
            github_cache,
            observations,
            local_files: crate::local_storage::LocalFiles::Disk,
            attachment_files: AttachmentFiles::new(dirs.attachments),
            bundles: ArchiveBundles::new(dirs.bundles),
            worker_logs_dir: Some(dirs.worker_logs),
            start,
            timers: *timers,
            started_at_ms,
            pairing_host: Arc::new(ThisMachine::new(Arc::clone(endpoints))),
            incoming,
            authorized_clients,
            store,
        })
    }

    pub(crate) fn build(&self) -> Build {
        self.build
    }

    pub fn clock(&self) -> &Clock {
        self.store.clock()
    }

    pub(crate) fn now_ms(&self) -> i64 {
        self.store.clock().now_ms()
    }

    pub(crate) fn unsupported(&self, unreadable: Option<&serde_json::Error>) -> ApiError {
        ApiError::unsupported_request("this hub", self.build.version(), unreadable)
    }

    pub(super) fn providers(&self) -> Arc<ProviderSet> {
        self.providers.read().clone()
    }

    /// One the hub isn't set up with, such as one taken out of its settings, is unavailable until it's back.
    pub(super) fn provider(&self, name: &ProviderName) -> Result<Arc<dyn Provider>, ApiError> {
        self.providers()
            .get(name)
            .ok_or_else(|| ApiError::new(ErrorCode::Unavailable, format!("there's no provider {name}")))
    }

    pub(crate) fn worker_builds(&self) -> providers::WorkerBuilds {
        self.providers().workers().clone()
    }

    /// Stops the hub's jobs as the hub stops, before its workers are stopped or left. A sign-in left waiting is
    /// recorded as ended as the next hub starts, and a workspace's changes are read again as its worker says its
    /// branches to the next hub.
    pub(crate) fn stop_jobs(&self) {
        self.own_reads.stop();
        self.line_reads.stop();
        self.sign_ins.stop();
        self.model_lists.stop();
    }

    pub(crate) async fn shut_down_providers(&self) {
        self.providers().shut_down().await;
    }

    pub(crate) async fn blocking<T, F>(&self, f: F) -> Result<T, ApiError>
    where
        T: Send + 'static,
        F: FnOnce(&Store) -> Result<T, StoreError> + Send + 'static,
    {
        let store = self.store.clone();
        off_thread(move || f(&store)).await
    }

    /// Pass the operation ID only to the write that commits the RPC. Other writes in the same
    /// handler, such as setting a title after a prompt, must never claim its receipt.
    pub(crate) async fn committing<T, F>(&self, f: F) -> Result<T, ApiError>
    where
        T: Send + 'static,
        F: FnOnce(&Store) -> Result<T, StoreError> + Send + 'static,
    {
        let store = self.store.clone();
        off_thread(crate::store::operations::on_writer(move || f(&store))).await
    }

    /// Look up a request ID kept on the record itself. Deleting a comment loses this ID. A durable
    /// operation also has a receipt checked before dispatch, which survives the deletion.
    pub(crate) async fn made_earlier<T: MadeByRequest + Send + 'static>(
        &self,
        client_request_id: Option<&ClientRequestId>,
    ) -> Result<Option<T>, ApiError> {
        let Some(id) = client_request_id.cloned() else { return Ok(None) };
        self.blocking(move |store| store.made_by(&id)).await
    }

    pub(crate) async fn records_list(&self) -> Result<Records, ApiError> {
        let providers = self.provider_records.lock().await;
        let listing = self.model_lists.listed_with(self.blocking(Store::list_records));
        let listing = self.terminals.listed_with(listing);
        let (((listed, model_lists), terminals), observations) =
            self.observations.listed_with(&Level::Hub, listing).await;
        let listed = listed?;
        let hub_settings = listed.hub_settings.map(|settings| self.as_clients_see(settings));
        Ok(Records { providers: providers.clone(), terminals, model_lists, observations, hub_settings, ..listed })
    }

    pub(crate) async fn workspace(&self, id: &WorkspaceId) -> Result<Workspace, ApiError> {
        let id = id.clone();
        self.blocking(move |store| store.get_workspace(&id)).await
    }

    pub(crate) async fn route(self: &Arc<Self>, session_id: &SessionId, item: Item) {
        match self.live_session(session_id).await {
            Ok(session) => session.send_item(item).await,
            Err(e) => {
                warn!(
                    name: "session.unknown_output",
                    %session_id,
                    error = %e,
                    "Dropping output for an unknown session"
                );
            }
        }
    }

    pub(crate) async fn live_session(self: &Arc<Self>, id: &SessionId) -> Result<Arc<LiveSession>, ApiError> {
        if let Some(session) = self.sessions.lock().live.get(id) {
            return Ok(session.clone());
        }
        let owned = id.clone();
        let starting = self.blocking(move |store| Starting::read(store, &owned)).await?;
        self.sessions.lock().keep(id, || LiveSession::start(self, starting, None))
    }

    pub(crate) fn status(&self) -> HubStatus {
        let running_sessions = self.sessions.lock().live.values().filter(|session| session.counts_as_running()).count();
        let (workers, oldest_running_worker_protocol) = self.workers_running();
        HubStatus {
            pid: std::process::id(),
            hub_version: self.build.version().to_string(),
            protocol_version: versions::CLIENTS.newest,
            started_at_ms: self.started_at_ms,
            workers,
            running_sessions: u32::try_from(running_sessions).unwrap_or(u32::MAX),
            clients: self.clients.load(Ordering::Relaxed),
            on_demand: self.start == HubStart::OnDemand,
            started_by: Some(self.start),
            build_number: self.build.number(),
            running_setups: u32::try_from(self.setup_gates.lock().len()).unwrap_or(u32::MAX),
            requests: self.requests.load(Ordering::Relaxed),
            keeping_awake: self.awake.holding(),
            // Every worker dials its hub, and a restart leaves them running.
            keeps_workers: true,
            oldest_protocol_version: Some(versions::CLIENTS.oldest),
            oldest_running_worker_protocol: Some(oldest_running_worker_protocol),
            open_terminals: u32::try_from(self.terminals.count()).unwrap_or(u32::MAX),
        }
    }

    /// A worker joins them once its hello has chosen its version, and a closed one is still among them until whatever
    /// ends it has given back its instance.
    pub(super) fn workers_running(&self) -> (u32, u32) {
        let workers = self.workers.lock();
        let oldest = workers
            .values()
            .filter(|link| link.is_open())
            .filter_map(|link| link.version())
            .fold(versions::WORKERS.newest, u32::min);
        (u32::try_from(workers.len()).unwrap_or(u32::MAX), oldest)
    }

    pub(crate) fn work_changed(&self) {
        self.awake.work_changed();
    }
}

pub(crate) async fn off_thread<T, E>(f: impl FnOnce() -> Result<T, E> + Send + 'static) -> Result<T, ApiError>
where
    T: Send + 'static,
    E: Into<ApiError> + Send + 'static,
{
    let span = Span::current();
    let ran = tokio::task::spawn_blocking(move || span.in_scope(f)).await;
    ran.map_err(|e| internal(e.to_string()))?.map_err(Into::into)
}

pub(super) fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

#[cfg(test)]
mod tests {
    use protocol::client::ApiError;
    use tracing::Instrument as _;

    #[tokio::test]
    async fn what_runs_off_the_async_threads_is_in_the_spans_its_asked_for_in() {
        let _logs = telemetry_sdk::testing::Logs::capture();
        let named = || Ok::<_, ApiError>(tracing::Span::current().metadata().map(tracing::Metadata::name));

        let within = super::off_thread(named).instrument(crate::spans::request(1, 2)).await.unwrap();

        assert_eq!(within, Some("request"));
    }
}
