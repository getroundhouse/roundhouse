use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use agents::{AgentOptions, AgentPreflight, DrainGrace};
use parking_lot::Mutex;
use protocol::model::{CliSource, CliVersion};
use protocol::worker::preflight::{
    ModelDiscovery, ModelDiscoveryOutcome, ModelDiscoveryProgress, ModelDiscoveryRequest, ModelDiscoverySubmission,
};
use rrpc::{Admission, Error, Feed, Result};
use rrpc_jobs::{Access, Cancellation, Job, Ledger, Phase, Recovery, Refusal, Report, Run, Start};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::super::State;

pub(super) type StatusFeed = Admission<Feed<Report, Report>, Refusal>;

struct ActiveJob {
    cancel: watch::Sender<bool>,
    handle: JoinHandle<()>,
}

struct LedgerState {
    stopping: bool,
    ledger: Ledger<ModelDiscovery>,
    changes: watch::Sender<()>,
    active: HashMap<[u8; 16], ActiveJob>,
}

pub(super) struct PreflightJobs {
    epoch: Instant,
    worker: Arc<State>,
    state: Mutex<LedgerState>,
}

enum DiscoveryError {
    TimedOut,
    Cancelled,
    Failed(String),
}

impl From<agents::AgentError> for DiscoveryError {
    fn from(error: agents::AgentError) -> Self {
        Self::Failed(error.to_string())
    }
}

type Discovered = std::result::Result<ModelDiscoveryOutcome, DiscoveryError>;

struct Reports {
    jobs: Arc<PreflightJobs>,
    job: Job<ModelDiscovery>,
    changes: watch::Receiver<()>,
    revision: u64,
}

impl rrpc::FeedSource<Report> for Reports {
    async fn next(&mut self) -> Result<rrpc::Change<Report>> {
        loop {
            self.changes.changed().await.map_err(|_| Error::Disconnected)?;
            let state = self.jobs.state.lock();
            let status = state.ledger.status(self.job, Access::Controller)?;
            if status.revision == self.revision {
                continue;
            }
            self.revision = status.revision;
            let value = state.ledger.report(&self.job.run(), Access::Controller)?;
            return Ok(rrpc::Change::Value { value, through: self.revision });
        }
    }
}

impl PreflightJobs {
    pub(super) fn new(worker: Arc<State>) -> Self {
        let state = LedgerState {
            stopping: false,
            ledger: Ledger::default(),
            changes: watch::Sender::new(()),
            active: HashMap::new(),
        };
        Self { epoch: Instant::now(), worker, state: Mutex::new(state) }
    }

    fn now_ms(&self) -> u64 {
        u64::try_from(self.epoch.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    pub(super) fn start_models(
        self: &Arc<Self>,
        job: Job<ModelDiscovery>,
        request: ModelDiscoveryRequest,
    ) -> Result<ModelDiscoverySubmission> {
        let mut state = self.state.lock();
        if state.stopping {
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
        let watcher = Reports { jobs: self.clone(), job, changes: state.changes.subscribe(), revision: initial_rev };
        Ok(Admission::Accepted(Feed::new(report, initial_rev).follow(watcher)))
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

    /// Starts no more. Those running go on until [`Self::stop_all`].
    pub(super) fn refuse(&self) {
        self.state.lock().stopping = true;
    }

    /// Returns once every CLI it ran has gone.
    pub(super) async fn stop_all(&self) {
        let active = {
            let mut state = self.state.lock();
            state.stopping = true;
            let active = std::mem::take(&mut state.active);
            for (id, job) in &active {
                let _ = state.ledger.cancel(Job::from_id(*id), Access::Controller);
                job.cancel.send_replace(true);
            }
            if !active.is_empty() {
                state.changes.send_replace(());
            }
            active
        };
        for job in active.into_values() {
            let _ = job.handle.await;
        }
    }

    fn advance(
        &self,
        job: Job<ModelDiscovery>,
        step: ModelDiscoveryProgress,
    ) -> std::result::Result<(), DiscoveryError> {
        let mut state = self.state.lock();
        match state.ledger.progress(job, step, self.now_ms()) {
            Ok(()) => {
                state.changes.send_replace(());
                Ok(())
            }
            Err(Error::Expired) => Err(DiscoveryError::TimedOut),
            Err(_) => Err(DiscoveryError::Cancelled),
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
    ) -> Discovered {
        self.advance(job, ModelDiscoveryProgress::PreparingCli)?;
        let config = &self.worker.config;
        let prepared = config.prepare_cli(request.agent, request.cli_source);
        let prepared = tokio::select! {
            biased;
            early = stop_signal(deadline, cancel) => return Err(early),
            prepared = prepared => prepared?,
        };
        self.advance(job, ModelDiscoveryProgress::QueryingAgent)?;
        let room = self.scratch_room().map_err(DiscoveryError::Failed)?;
        let cli_version = prepared.managed_version().map(CliVersion::new);
        let options = AgentOptions {
            pid_file: Some(self.worker.call_pid_file("preflight")),
            login: request.login,
            drain_grace: DrainGrace(config.timers.agent_drain),
            ..prepared.options(config.home.as_deref(), config.machine.clone())
        };
        let found =
            agents::preflight_until(request.agent, &options, room.path(), stop_signal(deadline, cancel)).await??;
        Ok(match found {
            AgentPreflight::Ready { catalog, account } => {
                ModelDiscoveryOutcome::Found { catalog, cli_version, account }
            }
            AgentPreflight::NotLoggedIn => ModelDiscoveryOutcome::NotLoggedIn { cli_version },
        })
    }

    fn scratch_room(&self) -> std::result::Result<tempfile::TempDir, String> {
        private_files::create_dir_all(&self.worker.config.scratch_dir)
            .map_err(|e| format!("couldn't prepare scratch folder: {e}"))?;
        tempfile::Builder::new()
            .prefix("preflight-")
            .tempdir_in(&self.worker.config.scratch_dir)
            .map_err(|e| format!("couldn't create preflight folder: {e}"))
    }

    fn settle(&self, job: Job<ModelDiscovery>, discovered: Discovered) {
        let mut state = self.state.lock();
        state.active.remove(&job.run().id);
        // An accepted cancellation can race the CLI's answer. Confirm it only now that the CLI is gone.
        let cancelling =
            matches!(state.ledger.status(job, Access::Controller), Ok(status) if status.phase == Phase::Cancelling);
        let outcome = match discovered {
            Err(DiscoveryError::Cancelled) => None,
            _ if cancelling => None,
            Ok(outcome) => Some(outcome),
            Err(DiscoveryError::TimedOut) => {
                Some(ModelDiscoveryOutcome::Failed { message: "timed out discovering models".into() })
            }
            Err(DiscoveryError::Failed(message)) => Some(ModelDiscoveryOutcome::Failed { message }),
        };
        let now_ms = self.now_ms();
        let _ = match outcome {
            Some(outcome) => state.ledger.finish(job, outcome, now_ms),
            None => state.ledger.cancelled(job, now_ms),
        };
        state.changes.send_replace(());
    }
}

#[expect(clippy::disallowed_methods, reason = "enforces the per-request preflight timeout deadline")]
async fn stop_signal(deadline: Instant, cancel: &mut watch::Receiver<bool>) -> DiscoveryError {
    tokio::select! {
        biased;
        _ = cancel.wait_for(|cancelled| *cancelled) => DiscoveryError::Cancelled,
        () = tokio::time::sleep_until(deadline) => DiscoveryError::TimedOut,
    }
}
