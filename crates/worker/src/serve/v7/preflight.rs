use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use agents::{AgentOptions, AgentPreflight, DrainGrace};
use agents_managed::AgentClis;
use parking_lot::Mutex;
use protocol::model::{CliSource, CliVersion};
use protocol::paths::AGENTS_DIR;
use protocol::worker::preflight::{
    ModelDiscovery, ModelDiscoveryOutcome, ModelDiscoveryProgress, ModelDiscoveryRequest, ModelDiscoverySubmission,
};
use rrpc::{Admission, Error, Feed, Result};
use rrpc_jobs::{Access, Cancellation, Job, Ledger, Phase, Recovery, Refusal, Report, Run, Start};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::super::Config;

pub(super) type StatusFeed = Admission<Feed<Report, Report>, Refusal>;

struct Runtime {
    clis: AgentClis,
    scratch_dir: PathBuf,
    state_dir: PathBuf,
    home: Option<PathBuf>,
    machine: process::Environment,
    drain_grace: Duration,
}

struct ActiveJob {
    cancel: watch::Sender<bool>,
    handle: JoinHandle<()>,
}

struct LedgerState {
    ledger: Ledger<ModelDiscovery>,
    changes: watch::Sender<()>,
    active: HashMap<[u8; 16], ActiveJob>,
}

pub(super) struct PreflightJobs {
    epoch: Instant,
    runtime: Runtime,
    calls: AtomicU64,
    stopping: AtomicBool,
    state: Mutex<LedgerState>,
}

enum Interrupted {
    TimedOut,
    Cancelled,
}

enum RunOutcome {
    Done(std::result::Result<(AgentPreflight, Option<CliVersion>), String>),
    Interrupted(Interrupted),
}

impl PreflightJobs {
    pub(super) fn from_config(config: Config) -> Self {
        Self::new(Runtime {
            clis: config.clis,
            scratch_dir: config.scratch_dir,
            state_dir: config.state_dir,
            home: config.home,
            machine: config.machine,
            drain_grace: config.timers.agent_drain,
        })
    }

    #[cfg(any(test, feature = "testing"))]
    pub(super) fn for_test(
        clis: AgentClis,
        scratch_dir: PathBuf,
        state_dir: PathBuf,
        machine: process::Environment,
    ) -> Self {
        Self::new(Runtime {
            clis,
            scratch_dir,
            state_dir,
            home: None,
            machine,
            drain_grace: crate::Timers::DEFAULT.agent_drain,
        })
    }

    fn new(runtime: Runtime) -> Self {
        let (changes, _) = watch::channel(());
        let state = LedgerState { ledger: Ledger::default(), changes, active: HashMap::new() };
        Self {
            epoch: Instant::now(),
            runtime,
            calls: AtomicU64::new(0),
            stopping: AtomicBool::new(false),
            state: Mutex::new(state),
        }
    }

    fn now_ms(&self) -> u64 {
        u64::try_from(self.epoch.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    pub(super) fn start_models(
        self: &Arc<Self>,
        job: Job<ModelDiscovery>,
        request: ModelDiscoveryRequest,
    ) -> Result<ModelDiscoverySubmission> {
        if self.stopping.load(Ordering::SeqCst) {
            return Ok(ModelDiscoverySubmission::Stopping);
        }
        if !agents::supports_model_discovery(request.agent) || request.cli_source == CliSource::Unknown {
            return Ok(ModelDiscoverySubmission::Unsupported);
        }
        if request.timeout_ms == 0 {
            return Err(Error::Malformed);
        }
        let now_ms = self.now_ms();
        let deadline = Instant::now() + Duration::from_millis(request.timeout_ms);
        let login_tag = request
            .login
            .as_ref()
            .map(|login| *uuid::Uuid::new_v5(&uuid::Uuid::NAMESPACE_OID, login.token.as_str().as_bytes()).as_bytes());
        let exclusive = rrpc::encode((request.agent, request.cli_source, login_tag)).ok();
        let start = Start {
            job,
            exclusive,
            deadline_ms: now_ms.saturating_add(request.timeout_ms),
            recovery: Recovery::MarkLost,
        };
        let mut state = self.state.lock();
        if self.stopping.load(Ordering::SeqCst) {
            return Ok(ModelDiscoverySubmission::Stopping);
        }
        let _ = state.ledger.expire(now_ms);
        match state.ledger.admit(start, now_ms) {
            Ok(rrpc_jobs::Admission::Started(accepted)) => {
                state.ledger.stoppable(accepted, true)?;
                let (cancel_tx, cancel_rx) = watch::channel(false);
                let handle = tokio::spawn(Arc::clone(self).run_discovery(accepted, request, deadline, cancel_rx));
                state.active.insert(accepted.run().id, ActiveJob { cancel: cancel_tx, handle });
                state.changes.send_replace(());
                Ok(ModelDiscoverySubmission::Started(accepted))
            }
            Ok(rrpc_jobs::Admission::Existing(existing)) => Ok(ModelDiscoverySubmission::Existing(existing)),
            Err(Error::Conflict) => Ok(ModelDiscoverySubmission::IdInUse),
            Err(error) => Err(error),
        }
    }

    pub(super) fn status_feed(self: &Arc<Self>, run: &Run) -> Result<StatusFeed> {
        let state = self.state.lock();
        let Ok(job) = state.ledger.lookup(run) else {
            return Ok(Admission::Refused(Refusal::UnknownOrExpired));
        };
        let initial_rev = state.ledger.status(job, Access::Controller)?.revision;
        let report = state.ledger.report(run, Access::Controller)?;
        let watcher = Arc::new(tokio::sync::Mutex::new((state.changes.subscribe(), initial_rev)));
        drop(state);
        let jobs = Arc::clone(self);
        Ok(Admission::Accepted(Feed::new(report, initial_rev).follow(move || {
            let watcher = Arc::clone(&watcher);
            let jobs = Arc::clone(&jobs);
            async move {
                let mut guard = watcher.lock().await;
                loop {
                    guard.0.changed().await.map_err(|_| Error::Disconnected)?;
                    let state = jobs.state.lock();
                    let status = state.ledger.status(job, Access::Controller)?;
                    if status.revision == guard.1 {
                        continue;
                    }
                    guard.1 = status.revision;
                    let report = state.ledger.report(&job.run(), Access::Controller)?;
                    return Ok(rrpc::Change::Value { value: report, through: status.revision });
                }
            }
        })))
    }

    pub(super) fn cancel(&self, run: &Run) -> Result<Cancellation> {
        let mut state = self.state.lock();
        let Ok(job) = state.ledger.lookup(run) else {
            return Ok(Cancellation::UnknownOrExpired);
        };
        let outcome = state.ledger.cancel(job, Access::Controller)?;
        if outcome == Cancellation::Requested {
            if let Some(active) = state.active.get(&run.id) {
                active.cancel.send_replace(true);
            }
            state.changes.send_replace(());
        }
        Ok(outcome)
    }

    pub(super) async fn stop_all(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        let handles: Vec<JoinHandle<()>> = {
            let mut state = self.state.lock();
            let active = std::mem::take(&mut state.active);
            for (id, job) in &active {
                let _ = state.ledger.cancel(Job::from_id(*id), Access::Controller);
                job.cancel.send_replace(true);
            }
            if !active.is_empty() {
                state.changes.send_replace(());
            }
            active.into_values().map(|job| job.handle).collect()
        };
        for handle in handles {
            let _ = handle.await;
        }
    }

    fn advance(&self, job: Job<ModelDiscovery>, step: ModelDiscoveryProgress) -> std::result::Result<(), Interrupted> {
        let mut state = self.state.lock();
        match state.ledger.progress(job, step, self.now_ms()) {
            Ok(()) => {
                state.changes.send_replace(());
                Ok(())
            }
            Err(Error::Expired) => Err(Interrupted::TimedOut),
            Err(_) => Err(Interrupted::Cancelled),
        }
    }

    async fn run_discovery(
        self: Arc<Self>,
        job: Job<ModelDiscovery>,
        request: ModelDiscoveryRequest,
        deadline: Instant,
        mut cancel: watch::Receiver<bool>,
    ) {
        let outcome = self.execute(job, request, deadline, &mut cancel).await;
        self.settle(job, outcome);
    }

    async fn execute(
        &self,
        job: Job<ModelDiscovery>,
        request: ModelDiscoveryRequest,
        deadline: Instant,
        cancel: &mut watch::Receiver<bool>,
    ) -> RunOutcome {
        if let Err(early) = self.advance(job, ModelDiscoveryProgress::PreparingCli) {
            return RunOutcome::Interrupted(early);
        }
        let prepared = match race(
            self.runtime.clis.prepare_selected(request.agent, request.cli_source, &self.runtime.machine),
            deadline,
            cancel,
        )
        .await
        {
            Ok(Ok(cli)) => cli,
            Ok(Err(error)) => return RunOutcome::Done(Err(error.to_string())),
            Err(early) => return RunOutcome::Interrupted(early),
        };
        if let Err(early) = self.advance(job, ModelDiscoveryProgress::QueryingAgent) {
            return RunOutcome::Interrupted(early);
        }
        let room = match self.scratch_room() {
            Ok(room) => room,
            Err(message) => return RunOutcome::Done(Err(message)),
        };
        let cli_version = prepared.managed_version().map(CliVersion::new);
        let call = self.calls.fetch_add(1, Ordering::Relaxed);
        let options = AgentOptions {
            pid_file: Some(self.runtime.state_dir.join(AGENTS_DIR).join(format!("preflight-{call}.pid"))),
            login: request.login,
            drain_grace: DrainGrace(self.runtime.drain_grace),
            ..prepared.options(self.runtime.home.as_deref(), self.runtime.machine.clone())
        };
        let result = agents::preflight_until(request.agent, &options, room.path(), stop_signal(deadline, cancel)).await;
        drop(room);
        match result {
            Ok(Ok(preflight)) => RunOutcome::Done(Ok((preflight, cli_version))),
            Ok(Err(error)) => RunOutcome::Done(Err(error.to_string())),
            Err(early) => RunOutcome::Interrupted(early),
        }
    }

    fn scratch_room(&self) -> std::result::Result<tempfile::TempDir, String> {
        private_files::create_dir_all(&self.runtime.scratch_dir)
            .map_err(|e| format!("couldn't prepare scratch folder: {e}"))?;
        tempfile::Builder::new()
            .prefix("preflight-")
            .tempdir_in(&self.runtime.scratch_dir)
            .map_err(|e| format!("couldn't create preflight folder: {e}"))
    }

    fn settle(&self, job: Job<ModelDiscovery>, outcome: RunOutcome) {
        let mut state = self.state.lock();
        state.active.remove(&job.run().id);
        let now_ms = self.now_ms();
        let cancelling =
            matches!(state.ledger.status(job, Access::Controller), Ok(status) if status.phase == Phase::Cancelling);
        match outcome {
            RunOutcome::Interrupted(Interrupted::Cancelled) => {
                let _ = state.ledger.cancel(job, Access::Controller);
                let _ = state.ledger.cancelled(job, now_ms);
            }
            _ if cancelling => {
                let _ = state.ledger.cancelled(job, now_ms);
            }
            RunOutcome::Interrupted(Interrupted::TimedOut) => {
                let failed = ModelDiscoveryOutcome::Failed { message: "timed out discovering models".into() };
                let _ = state.ledger.finish(job, failed, now_ms);
            }
            RunOutcome::Done(Ok((AgentPreflight::Ready { catalog, account }, cli_version))) => {
                let found = ModelDiscoveryOutcome::Found { catalog, cli_version, account };
                let _ = state.ledger.finish(job, found, now_ms);
            }
            RunOutcome::Done(Ok((AgentPreflight::NotLoggedIn, cli_version))) => {
                let _ = state.ledger.finish(job, ModelDiscoveryOutcome::NotLoggedIn { cli_version }, now_ms);
            }
            RunOutcome::Done(Err(message)) => {
                let _ = state.ledger.finish(job, ModelDiscoveryOutcome::Failed { message }, now_ms);
            }
        }
        state.changes.send_replace(());
    }
}

#[expect(clippy::disallowed_methods, reason = "enforces the per-request preflight timeout deadline")]
async fn stop_signal(deadline: Instant, cancel: &mut watch::Receiver<bool>) -> Interrupted {
    if *cancel.borrow() {
        return Interrupted::Cancelled;
    }
    tokio::select! {
        biased;
        _ = cancel.wait_for(|cancelled| *cancelled) => Interrupted::Cancelled,
        () = tokio::time::sleep_until(deadline) => Interrupted::TimedOut,
    }
}

#[expect(clippy::disallowed_methods, reason = "enforces the per-request preflight timeout deadline")]
async fn race<T>(
    work: impl Future<Output = T>,
    deadline: Instant,
    cancel: &mut watch::Receiver<bool>,
) -> std::result::Result<T, Interrupted> {
    if *cancel.borrow() {
        return Err(Interrupted::Cancelled);
    }
    tokio::select! {
        biased;
        _ = cancel.wait_for(|cancelled| *cancelled) => Err(Interrupted::Cancelled),
        () = tokio::time::sleep_until(deadline) => Err(Interrupted::TimedOut),
        value = work => Ok(value),
    }
}
