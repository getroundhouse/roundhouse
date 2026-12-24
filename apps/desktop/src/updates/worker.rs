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

use super::location;
use super::problem::{Kind, OutOfReach, Problem, Step, problem};
use super::report::{Found, Package, Report};
use super::source::{SignedSource, ToKeep};
use super::updater::options;

/// Often enough that a release shows within minutes of being published.
const CHECK_EVERY: Duration = Duration::from_mins(10);

pub(super) struct Installation {
    runtime: Handle,
    sources: Sources,
    key: UpdateFeedKey,
    locate: Box<dyn Fn() -> Option<VelopackLocatorConfig> + Send + Sync>,
    pub(super) keeping: ToKeep,
    out_of_reach: OutOfReach,
    checks: Checks,
}

impl Installation {
    pub(super) fn new(
        runtime: Handle,
        sources: Sources,
        key: UpdateFeedKey,
        locate: impl Fn() -> Option<VelopackLocatorConfig> + Send + Sync + 'static,
        keeping: ToKeep,
        out_of_reach: OutOfReach,
    ) -> Arc<Self> {
        Arc::new(Self {
            runtime,
            sources,
            key,
            locate: Box::new(locate),
            keeping,
            out_of_reach,
            checks: Checks::default(),
        })
    }

    /// Dropping the selection cancels polling and discards even buffered reports.
    pub(super) fn start(
        self: &Arc<Self>,
        channel: Channel,
        switching: bool,
        asked: mpsc::Receiver<()>,
        cx: &mut App,
        mut report: impl FnMut(Report, &mut App) + 'static,
    ) -> Task<()> {
        let (reports, mut reported) = mpsc::channel(8);
        let polling = spawn_owned(&self.runtime, self.clone().keep_looking(channel, switching, asked, reports));
        cx.spawn(async move |cx| {
            let _polling = polling;
            while let Some(next) = reported.recv().await {
                cx.update(|cx| report(next, cx));
            }
        })
    }

    async fn open(
        self: Arc<Self>,
        channel: Channel,
        switching: bool,
        reports: mpsc::Sender<Report>,
    ) -> Result<Option<UpdateManager>, Problem> {
        // Velopack can retry reading the manifest even after the user switches again.
        let slot = self.checks.workers.clone().acquire_owned().await.map_err(|e| stopped(Step::Check, e))?;
        spawn_blocking(move || {
            let _slot = slot;
            let paths = (self.locate)();
            let source = SignedSource::new(self.sources.clone(), channel, self.key, self.keeping.clone(), reports);
            let manager = match UpdateManager::new(source, Some(options()), paths.clone()) {
                Ok(manager) => manager,
                Err(velopack::Error::NotInstalled(_)) if !switching => return Ok(None),
                Err(e) => return Err(problem(Step::Check, &e)),
            };
            if let Some(problem) = location::installed(paths.as_ref()).and_then(|path| location::cant_install(&path)) {
                return Err(problem);
            }
            Ok(Some(manager))
        })
        .await
        .map_err(|e| stopped(Step::Check, e))?
    }

    pub(super) async fn keep_looking(
        self: Arc<Self>,
        channel: Channel,
        switching: bool,
        mut asked: mpsc::Receiver<()>,
        reports: mpsc::Sender<Report>,
    ) {
        let opened = self.clone().open(channel, switching, reports.clone()).await;
        let Ok(Some(manager)) = opened else {
            let _ = reports.send(Report::Unavailable(opened.err())).await;
            return;
        };
        while !asked.is_closed() {
            let keeping = self.keeping.now();
            let found = self.checks.newest(manager.clone()).await;
            // One look answers everyone who asked while it ran.
            let _ = asked.try_recv();
            if asked.is_closed() {
                return;
            }
            let checked_at = SystemTime::now();
            let reached = !matches!(&found, Err(problem) if problem.kind == Kind::Unreachable);
            let state = self.clone();
            let out_of_reach =
                spawn_blocking(move || state.out_of_reach.note(reached, checked_at)).await.unwrap_or_default();
            let finished = Report::Finished { found, out_of_reach, checked_at, keeping: keeping.clone() };
            if reports.send(finished).await.is_err() {
                return;
            }
            if self.keeping.now() != keeping {
                continue;
            }
            if let Ok(None) = tokio::time::timeout(CHECK_EVERY, asked.recv()).await {
                return;
            }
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
            manager.download_updates(&info, None).map_err(|e| problem(Step::Download, &e))?;
            Ok(Some(Package { manager, info }))
        })
        .await
        .map_err(|e| stopped(Step::Download, e))?
    }
}

fn stopped(step: Step, error: impl std::fmt::Display) -> Problem {
    Problem { kind: Kind::Failed(step), detail: error.to_string() }
}
