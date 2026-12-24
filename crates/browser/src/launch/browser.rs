use std::ffi::OsString;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use tokio::task::spawn_blocking;
use tokio::time::Instant;
use tracing::{info, warn};

use super::running::{ENDED_LIMIT, LaunchError, Running};
use super::switches::user_agent_with_a_window;
use crate::Version;
use crate::builds::{Build, Builds, KEPT};
use crate::client::{Client, Events};

/// How often a profile that couldn't be removed is tried again, while Chrome's helpers let go of it.
const REMOVING_AGAIN: Duration = Duration::from_millis(100);

/// Headless Chrome, started from the newest build that starts, with a throwaway profile. Dropping it ends the browser
/// and everything it started.
pub struct Browser {
    running: Running,
    version: Version,
    profile: PathBuf,
}

#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("there's no build of Chrome to start")]
    NoBuild,
    #[error("no build of Chrome started: {}", .0.iter().map(|(version, e)| format!("{version}: {e}")).collect::<Vec<_>>().join("; "))]
    NoneStarted(Vec<(Version, LaunchError)>),
    #[error("couldn't read the builds of Chrome: {0}")]
    Builds(io::Error),
    /// In the hub's own folders, which counts against no build, since any would have failed the same.
    #[error("couldn't write in {path}: {source}")]
    Folder { path: PathBuf, source: io::Error },
}

/// Why a start of one build failed: the build, so the one before it is tried, or the hub, so no other is.
enum Failed {
    Build(LaunchError),
    Hub(StartError),
}

impl From<LaunchError> for Failed {
    fn from(e: LaunchError) -> Self {
        Self::Build(e)
    }
}

impl From<StartError> for Failed {
    fn from(e: StartError) -> Self {
        Self::Hub(e)
    }
}

impl Browser {
    /// Starts the newest build in `builds`, or the one before it if it won't start. One that didn't start where the
    /// one before it did is marked, so it's neither started nor downloaded again, and the builds before those two
    /// are removed. When neither starts, nothing is marked, since then it's likely the machine and not the build.
    ///
    /// `profile` is emptied for the browser, and removed as it stops. Its stderr goes to the end of `log`.
    pub async fn start(builds: &Builds, profile: &Path, log: &Path) -> Result<(Self, Events), StartError> {
        let reading = builds.clone();
        let installed = spawn_blocking(move || reading.installed()).await.map_err(io::Error::other);
        let installed = installed.and_then(|read| read).map_err(StartError::Builds)?;
        if installed.is_empty() {
            return Err(StartError::NoBuild);
        }
        let mut failed = Vec::new();
        for build in installed.into_iter().take(KEPT) {
            match launch(&build, profile, log).await {
                Ok((browser, events)) => {
                    let (builds, wont_start) = (builds.clone(), failed.into_iter().map(|(build, _)| build).collect());
                    let _ = spawn_blocking(move || after_a_start(&builds, wont_start)).await;
                    return Ok((browser, events));
                }
                Err(Failed::Build(e)) => {
                    warn!(name: "browser.wont_start", version = %build.version(), error = %e, "A build of Chrome didn't start");
                    failed.push((build, e));
                }
                Err(Failed::Hub(e)) => return Err(e),
            }
        }
        Err(StartError::NoneStarted(failed.into_iter().map(|(build, e)| (build.version(), e)).collect()))
    }

    /// Shared, so [`crate::Contexts`] can follow the browser's tabs. The browser ends as this is dropped, whoever
    /// holds the client.
    pub fn client(&self) -> &Arc<Client> {
        self.running.client()
    }

    /// The browser's process ID, which is also the ID of the process group of every process it started.
    pub fn id(&self) -> u32 {
        self.running.id()
    }

    pub fn version(&self) -> Version {
        self.version
    }

    /// Returns once the browser has exited, as by crashing.
    pub async fn exited(&mut self) {
        self.running.exited().await;
    }

    /// Closes the browser, and removes its profile.
    pub async fn stop(self) {
        let Self { running, profile, .. } = self;
        running.stop().await;
        removed_once_let_go(profile).await;
    }
}

/// Starts `build`, first asking it for its user agent if no start has.
async fn launch(build: &Build, profile: &Path, log: &Path) -> Result<(Browser, Events), Failed> {
    let reading = build.clone();
    let known =
        spawn_blocking(move || reading.user_agent()).await.map_err(|e| StartError::Builds(io::Error::other(e)))?;
    let user_agent = if let Some(known) = known { known } else { asked_user_agent(build, profile, log).await? };
    let (running, events, _) =
        Running::start(&build.program(), &fresh(profile)?, Some(&user_agent), stderr(log)?).await?;
    info!(name: "browser.started", version = %build.version(), "Started Chrome");
    Ok((Browser { running, version: build.version(), profile: profile.to_path_buf() }, events))
}

/// Starts the build without a user agent given, for the one it sends, and keeps it with Chrome for headless taken out.
/// It has a separate profile, beside the browser's, which its helpers may not have let go of as the browser starts.
async fn asked_user_agent(build: &Build, profile: &Path, log: &Path) -> Result<String, Failed> {
    let mut asking = OsString::from(profile.as_os_str());
    asking.push("-asking");
    let stderr = stderr(log)?;
    let asking = fresh(Path::new(&asking))?;
    let said = async {
        let (started, _, said) = Running::start(&build.program(), &asking, None, stderr).await?;
        started.stop().await;
        Ok::<_, LaunchError>(said)
    };
    let said = said.await;
    removed_once_let_go(asking).await;
    let said = said?;
    let headless = said["userAgent"].as_str().filter(|said| !said.is_empty()).ok_or(LaunchError::NoUserAgent)?;
    let user_agent = user_agent_with_a_window(headless);
    // A save only spares a later start from asking Chrome again.
    let saving = build.clone();
    let copy = user_agent.clone();
    let saved = spawn_blocking(move || saving.keep_user_agent(&copy)).await.map_err(io::Error::other).flatten();
    if let Err(error) = saved {
        warn!(name: "browser.user_agent.unsaved", version = %build.version(), path = %build.dir().display(), %error,
              "Couldn't save Chrome's user agent");
    }
    Ok(user_agent)
}

fn after_a_start(builds: &Builds, wont_start: Vec<Build>) {
    for build in wont_start {
        if let Err(error) = builds.mark_wont_start(&build) {
            warn!(name: "browser.unmarked", version = %build.version(), %error, "Couldn't mark a build that didn't start");
        }
    }
    if let Err(error) = builds.tidy() {
        warn!(name: "browser.untidied", %error, "Couldn't remove the builds of Chrome no longer kept");
    }
}

fn fresh(profile: &Path) -> Result<PathBuf, StartError> {
    emptied(profile)
        .and_then(|()| fs::create_dir_all(profile))
        .map_err(|source| folder(profile.to_path_buf(), source))?;
    Ok(profile.to_path_buf())
}

/// Chrome's helpers can go a moment after the browser, and Windows removes no file a process has open.
async fn removed_once_let_go(dir: PathBuf) {
    let until = Instant::now() + ENDED_LIMIT;
    loop {
        let removing = dir.clone();
        let removed = spawn_blocking(move || emptied(&removing)).await.map_err(io::Error::other).and_then(|done| done);
        match removed {
            Ok(()) => return,
            Err(_) if Instant::now() < until => {
                #[expect(clippy::disallowed_methods, reason = "the pace between tries, while Chrome's helpers go")]
                tokio::time::sleep(REMOVING_AGAIN).await;
            }
            Err(error) => {
                warn!(name: "browser.profile.left", %error, "Couldn't remove the browser's profile");
                return;
            }
        }
    }
}

fn emptied(dir: &Path) -> io::Result<()> {
    match fs::remove_dir_all(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        emptied => emptied,
    }
}

fn stderr(log: &Path) -> Result<Option<File>, StartError> {
    telemetry_sdk::move_aside_if_long(log);
    let opened = File::options().create(true).append(true).open(log);
    Ok(Some(opened.map_err(|source| folder(log.to_path_buf(), source))?))
}

fn folder(path: PathBuf, source: io::Error) -> StartError {
    StartError::Folder { path, source }
}
