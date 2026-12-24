use std::sync::Arc;
use std::time::{Duration, SystemTime};

use client_core::runtime::spawn_owned;
use gpui_kit::{App, Task};
use tokio::runtime::Handle;
use tokio::sync::{Semaphore, mpsc};
use tokio::task::spawn_blocking;
use update_feed::{Channel, Sources, UpdateFeedKey};
use velopack::locator::VelopackLocatorConfig;
use velopack::{UpdateCheck, UpdateManager};

use super::problem::{Kind, OutOfReach, Problem, Step, problem};
use super::report::{Found, Report};
use super::source::{SignedSource, ToKeep};
use super::updater::options;

/// Often enough that a release shows within minutes of being published.
const CHECK_EVERY: Duration = Duration::from_mins(10);

pub(super) struct Installation {
    runtime: Handle,
    sources: Sources,
    key: UpdateFeedKey,
    pub(super) paths: Option<VelopackLocatorConfig>,
    pub(super) keeping: ToKeep,
    out_of_reach: OutOfReach,
    checks: Checks,
}

impl Installation {
    pub(super) fn new(
        runtime: Handle,
        sources: Sources,
        key: UpdateFeedKey,
        paths: Option<VelopackLocatorConfig>,
        keeping: ToKeep,
        out_of_reach: OutOfReach,
    ) -> Arc<Self> {
        Arc::new(Self { runtime, sources, key, paths, keeping, out_of_reach, checks: Checks::default() })
    }

    pub(super) fn on(&self, channel: Channel) -> Result<Worker, velopack::Error> {
        let (reports, reported) = mpsc::channel(8);
        let source = SignedSource::new(self.sources.clone(), channel, self.key, self.keeping.clone(), reports.clone());
        let manager = UpdateManager::new(source, Some(options()), self.paths.clone())?;
        Ok(Worker { manager, reports, reported })
    }
}

pub(super) struct Worker {
    pub(super) manager: UpdateManager,
    reports: mpsc::Sender<Report>,
    reported: mpsc::Receiver<Report>,
}

impl Worker {
    /// The selection owns both the polling task and its reports. Dropping it discards even buffered results.
    pub(super) fn start(
        self,
        installation: &Arc<Installation>,
        asked: mpsc::Receiver<()>,
        cx: &mut App,
        mut report: impl FnMut(Report, &mut App) + 'static,
    ) -> Task<()> {
        let Self { manager, reports, mut reported } = self;
        let polling = spawn_owned(&installation.runtime, keep_looking(manager, installation.clone(), asked, reports));
        cx.spawn(async move |cx| {
            let _polling = polling;
            while let Some(next) = reported.recv().await {
                cx.update(|cx| report(next, cx));
            }
        })
    }
}

pub(super) async fn keep_looking(
    manager: UpdateManager,
    installation: Arc<Installation>,
    mut asked: mpsc::Receiver<()>,
    reports: mpsc::Sender<Report>,
) {
    while !asked.is_closed() {
        let keeping = installation.keeping.now();
        let found = installation.checks.newest(manager.clone()).await;
        // One look answers everyone who asked while it ran.
        let _ = asked.try_recv();
        if asked.is_closed() {
            return;
        }
        let checked_at = SystemTime::now();
        let reached = !matches!(&found, Err(problem) if problem.kind == Kind::Unreachable);
        let state = installation.clone();
        let out_of_reach =
            spawn_blocking(move || state.out_of_reach.note(reached, checked_at)).await.unwrap_or_default();
        let finished = Report::Finished { found, out_of_reach, checked_at, keeping: keeping.clone() };
        if reports.send(finished).await.is_err() {
            return;
        }
        if installation.keeping.now() != keeping {
            continue;
        }
        if let Ok(None) = tokio::time::timeout(CHECK_EVERY, asked.recv()).await {
            return;
        }
    }
}

pub(super) struct Checks {
    workers: Arc<Semaphore>,
    downloads: Arc<Semaphore>,
}

impl Default for Checks {
    fn default() -> Self {
        // One check can run alongside a previous channel's transfer. Velopack needs the package directory to itself.
        Self { workers: Arc::new(Semaphore::new(2)), downloads: Arc::new(Semaphore::new(1)) }
    }
}

impl Checks {
    pub(super) async fn newest(&self, manager: UpdateManager) -> Found {
        // Keep permits inside each blocking call. Cancellation stops waiting, but the call can still be running.
        let slot = self.workers.clone().acquire_owned().await.map_err(|e| stopped(Step::Check, e))?;
        let (slot, manager, checked) = spawn_blocking(move || {
            let checked = manager.check_for_updates();
            (slot, manager, checked)
        })
        .await
        .map_err(|e| stopped(Step::Check, e))?;
        let UpdateCheck::UpdateAvailable(info) = checked.map_err(|e| problem(Step::Check, &e))? else {
            return Ok(None);
        };
        let directory = self.downloads.clone().acquire_owned().await.map_err(|e| stopped(Step::Download, e))?;
        spawn_blocking(move || {
            let _permits = (slot, directory);
            manager.download_updates(&info, None).map(|()| Some(info)).map_err(|e| problem(Step::Download, &e))
        })
        .await
        .map_err(|e| stopped(Step::Download, e))?
    }
}

fn stopped(step: Step, error: impl std::fmt::Display) -> Problem {
    Problem { kind: Kind::Failed(step), detail: error.to_string() }
}
