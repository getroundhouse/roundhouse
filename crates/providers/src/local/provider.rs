use std::path::{Path, PathBuf};
use std::time::Duration;

use async_trait::async_trait;
use process::{Environment, ProcessRecord, Signal, signal_group};
use protocol::dialing::WorkerTicket;
use protocol::model::{InstanceId, ProviderName};
use protocol::paths::{AGENTS_DIR, WORKER_RECORD_FILE};
use tracing::{info, warn};

use crate::{
    Capabilities, Feature, Instance, InstanceState, Provider, ProviderError, Size, WorkerBuilds, WorkerCommand,
    WorkerLiveness, WorkerReach,
};

/// Long enough for an agent to stop its own tools.
const ORPHAN_GRACE: Duration = Duration::from_secs(3);
const KILLED_GRACE: Duration = Duration::from_secs(2);
/// Allows for three processes left there, each given [`ORPHAN_GRACE`] and then [`KILLED_GRACE`].
const STARTS_OR_STOPS_WITHIN: Duration = Duration::from_secs(3 * (ORPHAN_GRACE.as_secs() + KILLED_GRACE.as_secs()));

pub struct LocalConfig {
    pub worker_exe: PathBuf,
    pub instances_dir: PathBuf,
    pub workspaces_root: PathBuf,
    pub clones_dir: PathBuf,
    pub worker_logs_dir: PathBuf,
    /// Given over what a worker inherits from the hub.
    pub environment: Environment,
    /// Only the hub's own tests turn it off, to stand a script in for a worker, which couldn't dial.
    pub dials: bool,
    /// Read by a worker once a dial has failed, to find a hub that came back on another port. `None` for a worker that
    /// dials another endpoint.
    pub hub_address_file: Option<PathBuf>,
}

pub struct LocalFolders {
    pub workspaces: PathBuf,
    pub clones: PathBuf,
    pub temporary: PathBuf,
}

type Storage = dyn Fn(&InstanceId) -> Result<Option<LocalFolders>, ProviderError> + Send + Sync;

pub struct LocalProvider {
    storage: Option<std::sync::Arc<Storage>>,
    pub(super) config: LocalConfig,
}

impl LocalProvider {
    pub fn new(config: LocalConfig) -> Self {
        Self { config, storage: None }
    }

    #[must_use]
    pub fn with_storage(mut self, storage: std::sync::Arc<Storage>) -> Self {
        self.storage = Some(storage);
        self
    }

    pub(super) fn instance_dir(&self, instance_id: &InstanceId) -> PathBuf {
        self.config.instances_dir.join(instance_id.as_str())
    }

    pub(super) async fn end(&self, instance_id: &InstanceId, grace: Duration) {
        end_in(&self.instance_dir(instance_id), grace).await;
    }
}

/// What the worker's `end-worker` command runs on any provider's machine, so ending a worker's processes has one home.
pub async fn end_worker_in(dir: &Path, now: bool) {
    end_in(dir, if now { Duration::ZERO } else { ORPHAN_GRACE }).await;
}

async fn end_in(dir: &Path, grace: Duration) {
    if let Some(worker) = running_worker(dir).await {
        info!(name: "worker.left_running", pid = worker.pid, dir = %dir.display(), "Ending a worker still running in its instance");
        stop_groups(&[worker], grace).await;
    }
    stop_orphans(dir, ORPHAN_GRACE).await;
}

async fn running_worker(dir: &Path) -> Option<ProcessRecord> {
    let worker = ProcessRecord::read(&dir.join(WORKER_RECORD_FILE)).filter(|worker| worker.pid > 1)?;
    still_running(&worker).await.then_some(worker)
}

/// Signals every group at once, so each gets the whole of `grace`. A group can outlast its leader, so it's gone once
/// nothing is left of it, and set aside then, since its ID can be another's after.
async fn stop_groups(leaders: &[ProcessRecord], grace: Duration) {
    let mut left: Vec<&ProcessRecord> = leaders.iter().collect();
    if !grace.is_zero() {
        for leader in &left {
            signal_group(leader.pid, Signal::Terminate);
        }
        if gone_within(&mut left, grace).await {
            return;
        }
    }
    left.retain(|leader| leader.group_running());
    for leader in &left {
        warn!(
            name: "process.group_not_stopped",
            pid = leader.pid,
            "A group is still running after SIGTERM, so it's sent SIGKILL"
        );
        signal_group(leader.pid, Signal::Kill);
    }
    if !gone_within(&mut left, KILLED_GRACE).await {
        warn!(name: "process.group_not_killed", "A group is still running after SIGKILL");
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "the pace groups that have been asked to stop are looked at again until they've gone"
)]
async fn gone_within(left: &mut Vec<&ProcessRecord>, grace: Duration) -> bool {
    let deadline = tokio::time::Instant::now() + grace;
    loop {
        left.retain(|leader| leader.group_running());
        if left.is_empty() {
            return true;
        }
        if tokio::time::Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

fn create_dir(dir: &Path) -> Result<(), ProviderError> {
    std::fs::create_dir_all(dir).map_err(|e| ProviderError::io(format!("creating {}", dir.display()), e))
}

async fn still_running(agent: &ProcessRecord) -> bool {
    let agent = agent.clone();
    tokio::task::spawn_blocking(move || agent.is_running()).await.unwrap_or(false)
}

/// A record still here means the worker was killed without stopping that process. A group whose leader has gone is
/// left, since only the leader's start time shows the record is still that group's. Every other file here goes too,
/// such as the one holding an agent's token.
pub(super) async fn stop_orphans(instance_dir: &Path, grace: Duration) {
    let Ok(records) = std::fs::read_dir(instance_dir.join(AGENTS_DIR)) else {
        return;
    };
    let (mut orphans, mut files) = (Vec::new(), Vec::new());
    for record in records.flatten() {
        let path = record.path();
        if let Some(orphan) = ProcessRecord::read(&path).filter(|orphan| orphan.pid > 1)
            && still_running(&orphan).await
        {
            warn!(
                name: "process.orphan_found",
                pid = orphan.pid,
                "Stopping what a worker that was killed left running"
            );
            orphans.push(orphan);
        }
        files.push(path);
    }
    stop_groups(&orphans, grace).await;
    for file in files {
        let _ = std::fs::remove_file(&file);
    }
}

#[async_trait]
impl Provider for LocalProvider {
    fn name(&self) -> &'static str {
        ProviderName::LOCAL
    }

    /// Its workers run the hub's own executable, so it names no targets to be given workers for.
    fn capabilities(&self) -> Capabilities {
        Capabilities { targets: Vec::new(), features: vec![Feature::FilesystemSurvivesStop] }
    }

    async fn environment(&self) -> Result<crate::WorkerEnvironment, ProviderError> {
        Ok(crate::WorkerEnvironment::HUB_MACHINE)
    }

    fn starts_or_stops_within(&self) -> Duration {
        STARTS_OR_STOPS_WITHIN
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
        create_dir(&self.instance_dir(instance_id))
    }

    fn workers_reach(&self) -> WorkerReach {
        if self.config.dials { WorkerReach::Loopback } else { WorkerReach::Command }
    }

    /// Its workers run the hub's own executable, so there's none to put in place. A running worker is left running,
    /// since ending it is the hub's to ask for.
    async fn start(
        &self,
        instance_id: &InstanceId,
        _workers: &WorkerBuilds,
        ticket: Option<&WorkerTicket>,
    ) -> Result<(), ProviderError> {
        let dir = self.instance_dir(instance_id);
        create_dir(&dir)?;
        if running_worker(&dir).await.is_some() {
            return Ok(());
        }
        // For when the hub was killed along with its worker, so `end_worker` never ran.
        stop_orphans(&dir, ORPHAN_GRACE).await;
        if !self.config.dials {
            return Ok(());
        }
        let ticket = ticket.ok_or(ProviderError::Unsupported("start a worker without a ticket"))?;
        let folders = if let Some(storage) = self.storage.clone() {
            let id = instance_id.clone();
            tokio::task::spawn_blocking(move || storage(&id))
                .await
                .map_err(|e| ProviderError::io("finding Local storage", std::io::Error::other(e)))??
        } else {
            None
        };
        super::starting::start_dialing(&self.config, folders, instance_id, &dir, ticket).await
    }

    async fn end_worker(&self, instance_id: &InstanceId) -> Result<(), ProviderError> {
        self.end(instance_id, ORPHAN_GRACE).await;
        Ok(())
    }

    async fn kill_worker(&self, instance_id: &InstanceId) -> Result<(), ProviderError> {
        self.end(instance_id, Duration::ZERO).await;
        Ok(())
    }

    async fn destroy(&self, instance_id: &InstanceId) -> Result<(), ProviderError> {
        self.end_worker(instance_id).await?;
        let dir = self.instance_dir(instance_id);
        match std::fs::remove_dir_all(&dir) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(ProviderError::io(format!("removing {}", dir.display()), e))
            }
            _ => Ok(()),
        }
    }

    async fn list(&self) -> Result<Vec<Instance>, ProviderError> {
        let dir = &self.config.instances_dir;
        let entries = match std::fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(ProviderError::io(format!("reading {}", dir.display()), e)),
        };
        let instance_id = |entry: &std::fs::DirEntry| entry.file_name().to_string_lossy().into_owned().into();
        // A directory is never asleep.
        let instances = entries.flatten().filter(|entry| entry.path().is_dir()).map(|entry| Instance {
            instance_id: instance_id(&entry),
            state: InstanceState::Running,
            base_image: false,
            epoch: None,
        });
        Ok(instances.collect())
    }

    async fn workers_running(&self) -> Result<Vec<InstanceId>, ProviderError> {
        let mut running = Vec::new();
        for instance in self.list().await? {
            if running_worker(&self.instance_dir(&instance.instance_id)).await.is_some() {
                running.push(instance.instance_id);
            }
        }
        Ok(running)
    }

    /// The worker's state, by the claim it holds, as [`claim_liveness`] says. A worker an earlier build left listening
    /// holds it too, since every worker takes it, so an instance that was never claimed is unknown.
    async fn worker_state(&self, instance_id: &InstanceId) -> Result<WorkerLiveness, ProviderError> {
        let dir = self.instance_dir(instance_id);
        Ok(tokio::task::spawn_blocking(move || super::claimed::claim_liveness(&dir))
            .await
            .unwrap_or(WorkerLiveness::Unknown))
    }

    /// `worker --attach` reaches a worker an earlier build left listening. Goes at worker protocol 7: every worker of a
    /// build since dials its hub.
    async fn connect(&self, instance_id: &InstanceId) -> Result<WorkerCommand, ProviderError> {
        let dir = self.instance_dir(instance_id);
        if !dir.is_dir() {
            return Err(ProviderError::NotFound(instance_id.clone()));
        }
        let text = |path: &Path| path.to_string_lossy().into_owned();
        let transport = if self.config.dials { "--attach" } else { "--stdio" };
        Ok(WorkerCommand {
            program: text(&self.config.worker_exe),
            args: vec![
                "worker".into(),
                transport.into(),
                "--workspaces-root".into(),
                text(&self.config.workspaces_root),
                "--state-dir".into(),
                text(&dir),
                "--clones-dir".into(),
                text(&self.config.clones_dir),
            ],
            // The hub gives every command it runs the machine's environment.
            env: Vec::new(),
        })
    }

    async fn make_base_image(&self, _instance_id: &InstanceId) -> Result<Option<u64>, ProviderError> {
        Err(ProviderError::Unsupported("make base images"))
    }
}
