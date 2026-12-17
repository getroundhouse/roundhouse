//! Stands in for a provider other than the local one, which a test can't otherwise get, serving the
//! local provider over the provider protocol. It writes what it made and started to files, since the local provider
//! has no tools to show either in.

#![expect(clippy::unwrap_used, reason = "a test program, so failing loudly is what it should do")]

use std::io::Write as _;
use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use clap::Parser;
use protocol::dialing::WorkerTicket;
use protocol::model::InstanceId;
use providers::local::{LocalConfig, LocalProvider};
use providers::{
    Capabilities, ClonePersistence, Feature, Instance, Provider, ProviderError, Size, WorkerBuilds, WorkerEnvironment,
    WorkerFilesystem, WorkerMachines,
};

#[derive(Parser)]
struct Args {
    /// Only the hub's Provider 2 tests select this transport.
    #[arg(long)]
    provider_two: bool,
    /// The binary that runs `worker --ticket`.
    #[arg(long)]
    worker: PathBuf,
    /// Where the local provider keeps its instances, apart from the hub's own local provider's.
    #[arg(long)]
    instances: PathBuf,
    /// The folder where workers make worktrees: the hub's folder, or with `--per-workspace` a separate folder that
    /// only the provider's workers use.
    #[arg(long)]
    workspaces_root: PathBuf,
    /// The hub's folder where workers keep their clones.
    #[arg(long)]
    clones: PathBuf,
    /// Where it writes the ID of each instance it makes.
    #[arg(long)]
    made: PathBuf,
    /// Where it writes the ID of each instance it starts a worker on, and the worker's ticket.
    #[arg(long)]
    tickets: PathBuf,
    #[command(flatten)]
    placement: Placement,
    /// Literal arguments after -- let the hub test how it launches a custom command.
    #[arg(last = true)]
    _extra: Vec<String>,
}

#[derive(clap::Args)]
struct Placement {
    /// Declare `WorkerFilesystem::Separate` instead of sharing the hub's filesystem.
    #[arg(long)]
    separate: bool,
    /// Declare `ClonePersistence::Ephemeral` and wipe `--clones` on `destroy` to simulate an ephemeral VM.
    #[arg(long)]
    ephemeral: bool,
    /// Declare `WorkerMachines::PerWorkspace` and wipe `--workspaces-root` on `destroy`, as a machine that goes takes
    /// its workspace's files.
    #[arg(long)]
    per_workspace: bool,
}

struct Recording {
    local: LocalProvider,
    /// Tests can supply a provider-issued epoch inside each synthetic machine's directory.
    inventory: Option<PathBuf>,
    made: PathBuf,
    tickets: PathBuf,
    clones_dir: PathBuf,
    workspaces_root: PathBuf,
    environment: WorkerEnvironment,
}

#[async_trait]
impl Provider for Recording {
    fn name(&self) -> &'static str {
        "recording"
    }

    fn capabilities(&self) -> Capabilities {
        let mut capabilities = self.local.capabilities();
        capabilities.features.push(Feature::ProjectGithub);
        capabilities
    }

    async fn environment(&self) -> Result<WorkerEnvironment, ProviderError> {
        Ok(self.environment)
    }

    fn starts_or_stops_within(&self) -> std::time::Duration {
        self.local.starts_or_stops_within()
    }

    async fn create(
        &self,
        instance_id: &InstanceId,
        from: Option<&InstanceId>,
        size: Option<Size>,
    ) -> Result<(), ProviderError> {
        let there = self.local.list().await?.iter().any(|instance| &instance.instance_id == instance_id);
        self.local.create(instance_id, from, size).await?;
        if !there {
            note(&self.made, instance_id);
        }
        Ok(())
    }

    async fn start(
        &self,
        instance_id: &InstanceId,
        workers: &WorkerBuilds,
        ticket: Option<&WorkerTicket>,
    ) -> Result<(), ProviderError> {
        let mut started = std::fs::OpenOptions::new().create(true).append(true).open(self.started()).unwrap();
        started.write_all(&protocol::frame::encode(&workers).unwrap()).unwrap();
        if let Some(ticket) = ticket {
            let mut tickets = std::fs::OpenOptions::new().create(true).append(true).open(&self.tickets).unwrap();
            writeln!(tickets, "{instance_id} {}", ticket.as_str()).unwrap();
        }
        self.local.start(instance_id, workers, ticket).await
    }

    async fn end_worker(&self, instance_id: &InstanceId) -> Result<(), ProviderError> {
        self.local.end_worker(instance_id).await
    }

    async fn kill_worker(&self, instance_id: &InstanceId) -> Result<(), ProviderError> {
        self.local.kill_worker(instance_id).await
    }

    async fn destroy(&self, instance_id: &InstanceId) -> Result<(), ProviderError> {
        self.local.destroy(instance_id).await?;
        if self.environment.clones == ClonePersistence::Ephemeral {
            let _ = std::fs::remove_dir_all(&self.clones_dir);
        }
        if self.environment.machines == WorkerMachines::PerWorkspace {
            let _ = std::fs::remove_dir_all(&self.workspaces_root);
        }
        Ok(())
    }

    async fn list(&self) -> Result<Vec<Instance>, ProviderError> {
        let mut rows = self.local.list().await?;
        let Some(root) = self.inventory.clone() else { return Ok(rows) };
        tokio::task::spawn_blocking(move || {
            for row in &mut rows {
                let path = root.join(row.instance_id.as_str()).join("epoch");
                match std::fs::read_to_string(path) {
                    Ok(id) => row.epoch = Some(id.into()),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(ProviderError::io("reading a test allocation", e)),
                }
            }
            Ok(rows)
        })
        .await
        .unwrap()
    }

    async fn open_preflight(
        &self,
        launch: &protocol::provider::OpenPreflight,
    ) -> Result<protocol::provider::Command, ProviderError> {
        std::fs::write(self.made.with_extension("preflight"), protocol::frame::encode(launch).unwrap()).unwrap();
        self.local.open_preflight(launch).await
    }

    async fn make_base_image(&self, instance_id: &InstanceId) -> Result<Option<u64>, ProviderError> {
        self.local.make_base_image(instance_id).await
    }
}

impl Recording {
    fn started(&self) -> PathBuf {
        self.made.with_extension("started")
    }
}

fn note(path: &std::path::Path, instance_id: &InstanceId) {
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(path).unwrap();
    writeln!(file, "{instance_id}").unwrap();
}

// The installer runs the staged copy before the hub can give it the connection's arguments.
fn describe() {
    let program = std::env::current_exe().unwrap();
    let staging = program.parent().unwrap();
    let gate = staging.with_extension("hold");
    if gate.try_exists().unwrap() {
        let file = std::fs::File::open(gate).unwrap();
        process::ProcessRecord::write(&staging.join("describing"), std::process::id()).unwrap();
        // A failed test also releases the lock, so the process can always exit.
        file.lock_shared().unwrap();
    }
}

#[tokio::main]
async fn main() {
    // Record even an unexpected probe that wouldn't pass argument parsing.
    if let Some(path) = std::env::var_os("ROUNDHOUSE_TEST_PROVIDER_ARGV") {
        let mut file = std::fs::OpenOptions::new().create(true).append(true).open(path).unwrap();
        let args = std::env::args().skip(1).collect::<Vec<_>>().join("\0");
        write!(file, "{args}\0").unwrap();
    }
    if std::env::args_os().skip(1).eq(["describe"]) {
        return describe();
    }
    let args = Args::parse();
    let inventory = args.provider_two.then(|| args.instances.clone());
    let (clones_dir, workspaces_root) = (args.clones.clone(), args.workspaces_root.clone());
    // Each worker's log goes beside its instance's directory.
    let local = LocalProvider::new(LocalConfig {
        worker_exe: args.worker,
        instances_dir: args.instances.clone(),
        workspaces_root: args.workspaces_root,
        clones_dir: args.clones,
        worker_logs_dir: args.instances,
        environment: process::Environment::NONE,
        dials: true,
        hub_address_file: None,
    });
    let environment = WorkerEnvironment {
        filesystem: if args.placement.separate { WorkerFilesystem::Separate } else { WorkerFilesystem::Hub },
        clones: if args.placement.ephemeral { ClonePersistence::Ephemeral } else { ClonePersistence::Persistent },
        machines: if args.placement.per_workspace { WorkerMachines::PerWorkspace } else { WorkerMachines::Shared },
    };
    let binding_file = args.made.with_extension("binding");
    let provider: Arc<dyn Provider> = Arc::new(Recording {
        local,
        inventory,
        made: args.made,
        tickets: args.tickets,
        clones_dir,
        workspaces_root,
        environment,
    });
    let (stdin, stdout) = (tokio::io::stdin(), tokio::io::stdout());
    let build = protocol::this_build!().version();
    if args.provider_two {
        providers::serve::serve_v2(
            move |binding| {
                let pid = std::process::id();
                std::fs::write(&binding_file, format!("{pid} {} {}", binding.hub, binding.worker_build)).unwrap();
                Ok(provider.clone())
            },
            build,
            stdin,
            stdout,
        )
        .await
        .unwrap();
    } else {
        providers::serve::serve(Box::new(move |_| Ok(provider)), build, stdin, stdout).await.unwrap();
    }
}
