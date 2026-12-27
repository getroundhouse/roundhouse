use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use process::Environment;
use protocol::computer::{
    AbsolutePath, ClientCommand, CommandContext, CommandSpec, MAX_COMMAND_BYTES, MAX_COMMAND_TIME, Refusal, Submission,
};
use rrpc_jobs::Job;
use tokio::process::Command;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::task::spawn_blocking;
use uuid::Uuid;

use super::{running, shell};
use crate::Table;

/// How long a submission waits for the command before the hub is given its job to watch instead.
const REPLY_WITHIN: Duration = Duration::from_secs(2);
const MAX_AT_ONCE: usize = 16;
/// Output kept in memory in case the hub missed a result.
const MAX_RESULTS: usize = 16 * 1024 * 1024;

pub struct Commands {
    machine: Environment,
    home: PathBuf,
    pub(super) limit: Duration,
    pub(super) room: Arc<Semaphore>,
    jobs: Arc<Table>,
}

/// A command that can run but hasn't started.
pub(crate) struct Prepared {
    job: Job<ClientCommand>,
    request: Uuid,
    command: Command,
    room: OwnedSemaphorePermit,
}

impl Commands {
    /// `machine` is what a command is given beyond this process's own environment, and `home` is where one starts
    /// unless it says.
    pub fn new(machine: Environment, home: PathBuf) -> Self {
        let room = Arc::new(Semaphore::new(MAX_AT_ONCE));
        Self { machine, home, limit: MAX_COMMAND_TIME, room, jobs: Table::new(MAX_RESULTS) }
    }

    pub(crate) fn jobs(&self) -> &Arc<Table> {
        &self.jobs
    }

    /// A mounted folder or the login shell can be slow to look up. Keep the permit on the blocking thread
    /// even when the caller leaves.
    async fn blocking<T: Send + 'static>(
        &self,
        work: impl FnOnce(OwnedSemaphorePermit) -> Result<T, Refusal> + Send + 'static,
    ) -> Result<T, Refusal> {
        let room = Arc::clone(&self.room).try_acquire_owned().map_err(|_| Refusal::Busy)?;
        spawn_blocking(move || work(room)).await.unwrap_or(Err(Refusal::Unsupported))
    }

    /// The folder a command would start in, for the person to see before it runs.
    pub(crate) async fn resolve_folder(&self, cwd: Option<&str>) -> Result<AbsolutePath, Refusal> {
        let asked = match cwd {
            None | Some("" | "~") => self.home.clone(),
            Some(path) => match path.strip_prefix("~/") {
                Some(below) => self.home.join(below),
                None => self.home.join(path),
            },
        };
        self.blocking(move |_room| folder(&asked).ok_or(Refusal::UnknownFolder)).await
    }

    /// Checks exactly what was approved, without starting it. A matching job already in the table needs
    /// no preparation and must never be started again.
    pub(crate) async fn prepare(
        &self,
        cx: &CommandContext,
        job: Job<ClientCommand>,
        spec: CommandSpec,
    ) -> rrpc::Result<Result<Option<Prepared>, Refusal>> {
        if spec.command.trim().is_empty() || spec.command.len() > MAX_COMMAND_BYTES {
            return Ok(Err(Refusal::Unsupported));
        }
        let request = Uuid::new_v5(&Uuid::NAMESPACE_OID, &rrpc::encode((cx, &spec))?);
        if self.jobs.known(job, request)? {
            return Ok(Ok(None));
        }
        let machine = self.machine.clone();
        let prepare = move |room| {
            // The person approved this folder, so one that now leads elsewhere needs asking about again.
            if folder(Path::new(spec.cwd.as_str())).as_ref() != Some(&spec.cwd) {
                return Err(Refusal::TargetChanged);
            }
            let mut command = shell::command(&spec.command, &machine);
            command.current_dir(spec.cwd.as_str());
            machine.apply(command.as_std_mut());
            Ok(Some(Prepared { job, request, command, room }))
        };
        Ok(self.blocking(prepare).await)
    }

    /// Registers before returning. A job cancelled while waiting for a blocking thread never spawns a process.
    pub(crate) fn launch(&self, prepared: Prepared, until: Instant) -> rrpc::Result<()> {
        let Prepared { job, request, command, room } = prepared;
        let limit = self.limit;
        let jobs = Arc::clone(&self.jobs);
        self.jobs.submit(job, request, move |cancelled| async move {
            let launch = move || {
                let child = running::launch(command, &cancelled, until);
                (child, cancelled, room)
            };
            match spawn_blocking(launch).await {
                Ok((Ok(child), cancelled, _room)) => {
                    jobs.started(job);
                    running::run(child, limit, cancelled).await
                }
                Ok((Err(failed), ..)) => failed,
                Err(_) => running::unknown(),
            }
        })
    }

    pub(crate) async fn reply(&self, job: Job<ClientCommand>) -> rrpc::Result<Submission<ClientCommand>> {
        self.jobs.reply(job, REPLY_WITHIN).await
    }
}

fn folder(path: &Path) -> Option<AbsolutePath> {
    let folder = dunce::canonicalize(path).ok()?;
    if !folder.is_dir() {
        return None;
    }
    folder.into_os_string().into_string().ok().map(AbsolutePath::from)
}
