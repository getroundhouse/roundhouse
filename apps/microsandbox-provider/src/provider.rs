use std::io;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use microsandbox::sandbox::SandboxStatus;
use microsandbox::{MicrosandboxError, Sandbox};
use protocol::dialing::WorkerTicket;
use protocol::model::{HubId, InstanceId};
use protocol::provider::Hello;
use providers::{
    Capabilities, ClonePersistence, Feature, Instance, InstanceState, Provider, ProviderError, PublishedWorker, Size,
    WorkerBinary, WorkerBuild, WorkerBuilds, WorkerEnvironment, WorkerFilesystem, WorkerMachines,
};
use tracing::{info, warn};

use crate::msb::Pair;
use crate::naming::{HUB_LABEL, Names};
use crate::sandbox::{forwarded_port, free_udp_port, run, run_given, run_worker, running, status};
use crate::{base_image, guest};

/// What a sandbox is given when the hub names no size, as the owner chose on #3217. CPUs are
/// generous, since sandboxes share the host's cores and building this repository with 16 took under 5 minutes. Memory
/// is tight, since a sandbox holds about twice what it's given of the host's, as #3216 found. That build used at most
/// 11 GiB with 16 CPUs, so whether 10 is enough for a clean one isn't known yet.
const DEFAULT_SIZE: Size = Size { cpus: 16, memory_mib: 10 * 1024 };

/// The most space a sandbox's files can take on the hub's machine, rather than space each sandbox is given. A
/// sandbox's disk takes space there only as it fills, and gives no space back until the sandbox is destroyed. About
/// three times what building this repository and its tests takes, since a build's output grows as its branch changes.
const ROOT_DISK_MIB: u32 = 100 * 1024;

/// Booting a sandbox takes seconds, and putting a new worker in it a few more. It's also how long the hub waits for a
/// worker started there to dial it.
const STARTS_OR_STOPS_WITHIN: Duration = Duration::from_mins(2);

/// A setup script that runs longer is ended and making the sandbox fails, rather than the hub waiting on it until the
/// provider protocol's own limit.
const SET_UP_WITHIN: Duration = Duration::from_mins(10);

/// A hub's archive is about 30 MB, which this allows at a megabit a second, and it leaves the rest of a start most of
/// what the hub gives a request.
const FETCHED_WITHIN: Duration = Duration::from_mins(5);

/// How much longer than the fetch its script has, to check and unpack what came.
const UNPACKED_WITHIN: Duration = Duration::from_secs(30);

pub(crate) struct Microsandbox {
    names: Names,
    hub_id: HubId,
    hub_build: String,
    /// The `msb` the provider fetches, which starting a VM waits for. `None` where it's told one or fetches none.
    pair: Option<Arc<Pair>>,
}

impl Microsandbox {
    pub(crate) fn new(hello: &Hello, pair: Option<Arc<Pair>>) -> Self {
        Self { names: Names::of(&hello.hub_id), hub_id: hello.hub_id.clone(), hub_build: hello.build.clone(), pair }
    }

    async fn msb_is_here(&self) -> Result<(), ProviderError> {
        match &self.pair {
            Some(pair) => pair.here().await,
            None => Ok(()),
        }
    }

    /// Finding it doesn't start it.
    async fn sandbox(&self, instance_id: &InstanceId) -> Result<Option<Sandbox>, ProviderError> {
        match Sandbox::get(&self.names.sandbox(instance_id)).await {
            Ok(sandbox) => Ok(Some(sandbox)),
            Err(MicrosandboxError::SandboxNotFound(_)) => Ok(None),
            Err(e) => Err(failed("finding the sandbox", &e)),
        }
    }

    /// A sandbox made `from` a base image starts as a copy of that image's disk, with the size, the port and the label
    /// given here, since a snapshot carries none of them to what's made from it.
    async fn make(
        &self,
        instance_id: &InstanceId,
        from: Option<&InstanceId>,
        Size { cpus, memory_mib }: Size,
    ) -> Result<Sandbox, ProviderError> {
        let name = self.names.sandbox(instance_id);
        let forwarded = free_udp_port()?;
        let vcpus = u8::try_from(cpus).unwrap_or_else(|_| {
            warn!(name: "sandbox.cpus_cut", cpus, "Microsandbox gives a sandbox at most 255 CPUs, so it gets that many");
            u8::MAX
        });
        info!(
            name: "sandbox.making",
            sandbox = %name,
            image = guest::IMAGE,
            from = from.map(tracing::field::display),
            vcpus,
            memory_mib,
            root_disk_mib = ROOT_DISK_MIB,
            forwarded,
            "Making a sandbox"
        );
        let Some(from) = from else {
            return Sandbox::builder(&name)
                .image(guest::IMAGE)
                .root_disk(ROOT_DISK_MIB)
                .cpus(vcpus)
                .memory(memory_mib)
                .port_udp(forwarded, guest::WORKER_PORT)
                .label(HUB_LABEL, self.hub_id.as_str())
                .create_detached()
                .await
                .map_err(|e| failed("making the sandbox", &e));
        };
        let image = base_image::kept(&self.names.sandbox(from)).await?;
        let image = image.ok_or_else(|| ProviderError::NotFound(from.clone()))?;
        image
            .spawn_sandbox_with(|copy| {
                copy.name(name.as_str())
                    .cpus(vcpus)
                    .memory(memory_mib)
                    .port_udp(forwarded, guest::WORKER_PORT)
                    .label(HUB_LABEL, self.hub_id.as_str())
            })
            .await
            .map_err(|e| failed("making the sandbox from its base image", &e))
    }

    /// Stops the instance's sandbox if it runs, and removes it.
    async fn remove(&self, instance_id: &InstanceId) -> Result<(), ProviderError> {
        let Some(sandbox) = self.sandbox(instance_id).await? else { return Ok(()) };
        if status(&sandbox).await? == SandboxStatus::Running {
            sandbox.stop().await.map_err(|e| failed("stopping the sandbox", &e))?;
        }
        match Sandbox::remove(&self.names.sandbox(instance_id)).await {
            Ok(()) | Err(MicrosandboxError::SandboxNotFound(_)) => Ok(()),
            Err(e) => Err(failed("removing the sandbox", &e)),
        }
    }

    async fn set_up(sandbox: &Sandbox) -> Result<(), ProviderError> {
        if run(sandbox, "checking it's set up", &format!("test -e {}", guest::SET_UP), None).await.is_ok() {
            return Ok(());
        }
        run(sandbox, "setting the sandbox up", guest::SETUP, Some(SET_UP_WITHIN)).await?;
        run(sandbox, "noting it's set up", &format!("touch {}", guest::SET_UP), None).await?;
        Ok(())
    }

    async fn end(&self, instance_id: &InstanceId, now: bool) -> Result<(), ProviderError> {
        let Some(sandbox) = self.sandbox(instance_id).await? else { return Ok(()) };
        if status(&sandbox).await? != SandboxStatus::Running {
            return Ok(());
        }
        run(&sandbox, "ending the worker", &guest::end_worker_script(now), None).await.map(drop)
    }

    /// A worker running there already holds the instance, so the one this starts leaves it to that one and exits.
    async fn start_worker(
        &self,
        sandbox: &Sandbox,
        worker: WorkerBuild<'_>,
        ticket: &WorkerTicket,
    ) -> Result<(), ProviderError> {
        let hub = protocol::paths::daemon_version_line(&self.hub_build);
        let from = match worker {
            WorkerBuild::File(file) => {
                place_worker(sandbox, file).await?;
                format!("the worker configured on the hub for {}, which should be the hub's own build,", file.target)
            }
            WorkerBuild::Published(published) => {
                fetch_worker(sandbox, published, &hub).await?;
                format!("the worker in {}", published.url)
            }
        };
        let said = run_worker(sandbox, "asking the worker its build", vec!["--version".to_owned()], false).await?;
        if said.trim() != hub {
            let (said, hub) = (said.trim(), &self.hub_build);
            let why = format!("{from} says {said:?}, and the hub is {hub}, so the hub would refuse it");
            return Err(ProviderError::io("starting the worker", io::Error::other(why)));
        }
        let forwarded = forwarded_port(sandbox).await?;
        run_worker(sandbox, "starting the worker", guest::worker_args(ticket, forwarded), true).await?;
        info!(name: "worker.started", forwarded, "Started the worker, which dials the hub");
        Ok(())
    }
}

#[async_trait]
impl Provider for Microsandbox {
    fn name(&self) -> &'static str {
        crate::NAME
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            targets: vec![guest_target().into()],
            features: vec![Feature::Sizes, Feature::BaseImages, Feature::ProjectGithub],
        }
    }

    async fn info(&self) -> Option<protocol::provider::ProviderInfo> {
        use protocol::provider::{ProviderDetail, ProviderInfo};
        let mut command = if cfg!(target_os = "macos") {
            let mut read = tokio::process::Command::new("/usr/sbin/scutil");
            read.args(["--get", "ComputerName"]);
            read
        } else {
            tokio::process::Command::new("/bin/hostname")
        };
        let output =
            tokio::time::timeout(Duration::from_secs(1), command.kill_on_drop(true).output()).await.ok()?.ok()?;
        let value = String::from_utf8(output.stdout).ok()?.trim().to_owned();
        (output.status.success() && !value.is_empty())
            .then(|| ProviderInfo { first: ProviderDetail { label: "Host".into(), value }, second: None })
    }

    async fn environment(&self) -> Result<WorkerEnvironment, ProviderError> {
        Ok(WorkerEnvironment {
            filesystem: WorkerFilesystem::Separate,
            clones: ClonePersistence::Ephemeral,
            machines: WorkerMachines::PerWorkspace,
        })
    }

    fn starts_or_stops_within(&self) -> Duration {
        STARTS_OR_STOPS_WITHIN
    }

    async fn create(
        &self,
        instance_id: &InstanceId,
        from: Option<&InstanceId>,
        size: Option<Size>,
    ) -> Result<(), ProviderError> {
        self.msb_is_here().await?;
        let sandbox = match self.sandbox(instance_id).await? {
            Some(sandbox) => running(sandbox).await?,
            None => self.make(instance_id, from, size.unwrap_or(DEFAULT_SIZE)).await?,
        };
        Self::set_up(&sandbox).await
    }

    async fn start(
        &self,
        instance_id: &InstanceId,
        workers: &WorkerBuilds,
        ticket: Option<&WorkerTicket>,
    ) -> Result<(), ProviderError> {
        let ticket = ticket.ok_or(ProviderError::Unsupported("start a worker without a ticket"))?;
        self.msb_is_here().await?;
        let sandbox = self.sandbox(instance_id).await?.ok_or_else(|| ProviderError::NotFound(instance_id.clone()))?;
        let target = guest_target();
        let worker = workers.for_target(target).ok_or_else(|| {
            let why = format!(
                "the hub gave no worker for {target}. A hub from a release gives the one its release published, and \
                 a hub built from source needs a matching worker configured for that target"
            );
            ProviderError::io("starting the sandbox", io::Error::other(why))
        })?;
        let sandbox = running(sandbox).await?;
        self.start_worker(&sandbox, worker, ticket).await
    }

    async fn end_worker(&self, instance_id: &InstanceId) -> Result<(), ProviderError> {
        self.end(instance_id, false).await
    }

    async fn kill_worker(&self, instance_id: &InstanceId) -> Result<(), ProviderError> {
        self.end(instance_id, true).await
    }

    /// A base image is its snapshot, and its sandbox too if making the image was cut short.
    async fn destroy(&self, instance_id: &InstanceId) -> Result<(), ProviderError> {
        self.remove(instance_id).await?;
        base_image::remove(&self.names.sandbox(instance_id)).await
    }

    /// Lists this hub's sandboxes by their label and its base images by their names, without asking any sandbox, so a
    /// starting hub has its answer at once.
    async fn list(&self) -> Result<Vec<Instance>, ProviderError> {
        let mut instances = Vec::new();
        let mut cursor = None;
        loop {
            let page = Sandbox::list_with(|list| {
                let list = list.label(HUB_LABEL, self.hub_id.as_str());
                match cursor.take() {
                    Some(cursor) => list.cursor(cursor),
                    None => list,
                }
            })
            .await
            .map_err(|e| failed("listing the sandboxes", &e))?;
            for sandbox in page.sandboxes {
                let Some(instance_id) = self.names.instance(sandbox.name()) else { continue };
                let state = match sandbox.status().await {
                    Ok(status) => state_of(status),
                    // Removed since the page was read.
                    Err(MicrosandboxError::SandboxNotFound(_)) => continue,
                    Err(e) => return Err(failed("listing the sandboxes", &e)),
                };
                // status() rejects a same-name replacement. The listed sandbox's ID survives stops.
                let epoch = Some(sandbox.id().as_str().into());
                instances.push(Instance { instance_id, state, base_image: false, epoch });
            }
            match page.next_cursor {
                Some(next) => cursor = Some(next),
                None => break,
            }
        }
        for image in base_image::all().await? {
            let Some(instance_id) = self.names.instance(image.name()) else { continue };
            // One whose sandbox is still there is listed once, as the image it's becoming.
            instances.retain(|instance| instance.instance_id != instance_id);
            instances.push(Instance { instance_id, state: InstanceState::Stopped, base_image: true, epoch: None });
        }
        Ok(instances)
    }

    /// Asked again after it was cut short, it carries on from what was done: a snapshot there already is kept as it
    /// is, and the sandbox is removed once its disk is kept, so an image takes the room of one disk.
    async fn make_base_image(&self, instance_id: &InstanceId) -> Result<Option<u64>, ProviderError> {
        let name = self.names.sandbox(instance_id);
        let checkpoint = if let Some(image) = base_image::kept(&name).await? {
            image.head().await.ok().flatten()
        } else {
            let sandbox =
                self.sandbox(instance_id).await?.ok_or_else(|| ProviderError::NotFound(instance_id.clone()))?;
            Some(base_image::keep(&sandbox, &name).await?)
        };
        self.remove(instance_id).await?;
        // Roundhouse creates a single checkpoint. Its size_bytes is the capacity of its sparse virtual disk.
        let Some(checkpoint) = checkpoint else { return Ok(None) };
        Ok(checkpoint.storage_usage().await.ok().and_then(|usage| usage.allocated_bytes))
    }
}

fn guest_target() -> &'static str {
    if cfg!(target_arch = "aarch64") { "aarch64-unknown-linux-gnu" } else { "x86_64-unknown-linux-gnu" }
}

fn state_of(status: SandboxStatus) -> InstanceState {
    match status {
        SandboxStatus::Running => InstanceState::Running,
        SandboxStatus::Starting => InstanceState::Starting,
        SandboxStatus::Draining => InstanceState::Stopping,
        SandboxStatus::Created | SandboxStatus::Paused | SandboxStatus::Stopped | SandboxStatus::Crashed => {
            InstanceState::Stopped
        }
    }
}

/// Puts the hub's worker in the sandbox under another name first and then renames it, so a worker running from the one
/// there goes on with the file it started from. Keeps the one there if its SHA-256 matches the one the hub worked out.
async fn place_worker(sandbox: &Sandbox, worker: &WorkerBinary) -> Result<(), ProviderError> {
    let there = run(sandbox, "reading the worker's checksum", guest::WORKER_SHA256, None).await?;
    if there.trim() == worker.sha256 {
        return Ok(());
    }
    let bytes = tokio::fs::read(&worker.path)
        .await
        .map_err(|e| ProviderError::io(format!("reading the worker at {}", worker.path), e))?;
    let partial = format!("{}.partial", guest::WORKER);
    sandbox.fs().write(&partial, bytes).await.map_err(|e| failed("putting the worker in the sandbox", &e))?;
    let script = format!("chmod 755 {partial} && mv {partial} {}", guest::WORKER);
    run(sandbox, "putting the worker in place", &script, None).await?;
    info!(name: "worker.placed", sha256 = %worker.sha256, "Put the hub's worker in a sandbox");
    Ok(())
}

/// Has the sandbox fetch the archive the hub's release published and take the worker out of it, unless the worker it
/// holds already says it's the hub's build. A published worker's checksum is its archive's checksum. So unlike a
/// file's checksum, it can't tell what a sandbox holds. Nothing in the sandbox reads what was fetched until it has
/// that checksum.
async fn fetch_worker(sandbox: &Sandbox, worker: &PublishedWorker, hub: &str) -> Result<(), ProviderError> {
    // One that can't say its build is taken for another's, and replaced.
    let there = run(sandbox, "asking the worker there its build", guest::WORKER_BUILD, None).await.unwrap_or_default();
    if there.trim() == hub {
        return Ok(());
    }
    let what = format!("fetching the worker from {}", worker.url);
    let given = guest::fetch_worker_env(worker, FETCHED_WITHIN);
    run_given(sandbox, &what, guest::FETCH_WORKER, given, Some(FETCHED_WITHIN + UNPACKED_WITHIN)).await?;
    info!(name: "worker.fetched", url = %worker.url, sha256 = %worker.sha256, "A sandbox fetched the hub's worker");
    Ok(())
}

pub(crate) fn failed(what: &str, e: &MicrosandboxError) -> ProviderError {
    ProviderError::io(what, io::Error::other(e.to_string()))
}
