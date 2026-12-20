#[cfg(any(test, feature = "testing"))]
use std::ffi::OsStr;
use std::ffi::OsString;
#[cfg(windows)]
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};

use process::Detached;
use protocol::paths::{DaemonFiles, Paths};
use protocol::{Build, StampedBuild};

#[cfg(any(test, feature = "testing"))]
use crate::StartedHubs;
use crate::new_copy::publish_copy;
use crate::service::{self, Definition, Manager};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Daemon {
    /// The daemon's program, or the bundle that holds it, as [`DaemonFiles::at`] tells them apart.
    pub path: PathBuf,
    /// Only the daemon beside a client is known to be the client's build, so one named any other way has none.
    pub build: Option<StampedBuild>,
    /// In place of this process's environment, but for where the hub's data and workspaces are. Only a test gives one.
    pub(super) environment: Option<Vec<(OsString, OsString)>>,
    /// Starts the hub apart from this client, as [`Detached`] has it, in place of the daemon it starts, which
    /// is of this build and does it itself. Only a test whose daemon is a script names one.
    pub(super) starter: Option<PathBuf>,
    #[cfg(any(test, feature = "testing"))]
    pub(super) started: Option<StartedHubs>,
    pub(super) service: Option<Definition>,
}

impl Daemon {
    /// The daemon beside this binary, whose build is `build`.
    pub fn find(build: Build) -> io::Result<Self> {
        Self::beside(&std::env::current_exe()?, build)
    }

    pub fn in_place(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            build: None,
            environment: None,
            starter: None,
            #[cfg(any(test, feature = "testing"))]
            started: None,
            service: Definition::of_this_machine(),
        }
    }

    /// Follows symlinks first, so a hub started through an install's `current` link stays on that version.
    pub(super) fn beside(exe: &Path, build: Build) -> io::Result<Self> {
        let shipped = DaemonFiles::beside(&exe.canonicalize()?, Path::is_file);
        Ok(Self { build: build.stamped(), ..Self::in_place(shipped.whole()) })
    }

    /// Every hub it starts runs in only `vars`, and it looks for no service where this machine's service manager keeps
    /// one.
    #[cfg(any(test, feature = "testing"))]
    #[must_use]
    pub fn in_environment<'a>(mut self, vars: impl IntoIterator<Item = (&'a OsStr, &'a OsStr)>) -> Self {
        self.environment = Some(vars.into_iter().map(|(name, value)| (name.to_owned(), value.to_owned())).collect());
        self.service = None;
        self
    }

    /// Every hub it starts is started apart from this process by `starter`, a stand-in for the daemon's role.
    #[cfg(any(test, feature = "testing"))]
    #[must_use]
    pub fn started_by(mut self, starter: impl Into<PathBuf>) -> Self {
        self.starter = Some(starter.into());
        self
    }

    /// Keeps each hub it starts in `started`, and starts none once `started` is closed.
    #[cfg(any(test, feature = "testing"))]
    #[must_use]
    pub fn recording(mut self, started: &StartedHubs) -> Self {
        self.started = Some(started.clone());
        self
    }

    #[cfg(any(test, feature = "testing"))]
    #[must_use]
    pub fn with_service_defined_at(mut self, definition: Definition) -> Self {
        self.service = Some(definition);
        self
    }

    /// Start a detached hub after an update without opening a client connection or unlocking a key.
    pub fn start_if_needed(&self, paths: &Paths) -> io::Result<()> {
        if crate::is_running(paths) || self.service_for(&paths.data_dir)?.is_some() {
            return Ok(());
        }
        start_hub(paths, self)
    }

    pub(super) fn service_for(&self, data_dir: &Path) -> io::Result<Option<Manager>> {
        service::installed_for(self.service.as_ref(), data_dir)
    }

    fn detached(&self, exe: &Path) -> Detached {
        let mut detached = Detached::new(self.starter.as_deref().unwrap_or(exe), exe);
        if let Some(vars) = &self.environment {
            detached.command().env_clear().envs(vars.iter().map(|(name, value)| (name, value)));
        }
        detached
    }

    /// The program in the build's own copy, made the first time it's needed, or else the daemon's program.
    pub(super) fn to_start(&self, paths: &Paths) -> io::Result<PathBuf> {
        let daemon = DaemonFiles::at(&self.path);
        let Some(build) = &self.build else {
            return Ok(daemon.program());
        };
        let copy = paths.hub_copy_of(build, &daemon);
        let program = copy.program();
        // A copy appears only once it's whole and checked, so one that's there is ready. Another client can still
        // remove it before it starts, which `connect_or_start` allows for.
        if !program.is_file() || !copy.worker().is_file() {
            publish_copy(&daemon, build, &copy).map_err(|e| {
                let (from, to) = (self.path.display(), copy.whole().display());
                io::Error::new(e.kind(), format!("copying {from} to {to}: {e}"))
            })?;
        }
        Ok(program)
    }
}

/// The hub outlives this client, so nothing waits for it.
#[cfg(not(any(test, feature = "testing")))]
pub(super) fn start_hub(paths: &Paths, daemon: &Daemon) -> io::Result<()> {
    spawn_hub(paths, daemon).map(drop)
}

/// Starts a hub, or once the test's [`StartedHubs`] is closed, makes nothing, not even the hub's data directory, which
/// the test may have removed.
#[cfg(any(test, feature = "testing"))]
pub(super) fn start_hub(paths: &Paths, daemon: &Daemon) -> io::Result<()> {
    match &daemon.started {
        Some(started) => started.start(|| spawn_hub(paths, daemon)),
        None => spawn_hub(paths, daemon).map(drop),
    }
}

fn spawn_hub(paths: &Paths, daemon: &Daemon) -> io::Result<Child> {
    private_files::create_dir_all(&paths.data_dir)?;
    telemetry_sdk::move_aside_if_long(&paths.log);
    let log = private_files::file_options().create(true).append(true).open(&paths.log)?;
    // Whole paths, since the hub doesn't run where this client does. A bare name is looked up on `PATH` instead.
    let exe = daemon.to_start(paths)?;
    #[cfg(windows)]
    let exe = if daemon.build.is_some() { at_fixed_path(paths, exe, &log) } else { exe };
    let exe = if exe.components().count() > 1 { whole(&exe)? } else { exe };
    let data_dir = whole(&paths.data_dir)?;
    let mut hub = daemon.detached(&exe);
    hub.command()
        .args(["hub", "--on-demand"])
        .env(protocol::paths::ENV_HOME, &data_dir)
        .env(protocol::paths::ENV_WORKSPACES, whole(&paths.workspaces_root)?)
        // Not in this client's directory. Windows won't let a directory a process runs in be moved or deleted, and the
        // client's can be a workspace. On Linux, an updated app runs in the old AppImage's mount, which goes as it
        // quits.
        .current_dir(&data_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::from(log.try_clone()?))
        .stderr(Stdio::from(log));
    process::run_once_not_busy(|| hub.spawn())
        .map_err(|e| io::Error::new(e.kind(), format!("starting {}: {e}", exe.display())))
}

/// Falls back to the copy itself, which only costs the firewall asking again whether it may listen.
#[cfg(windows)]
fn at_fixed_path(paths: &Paths, copy: PathBuf, mut log: &File) -> PathBuf {
    use std::io::Write;
    match super::fixed::place(paths, &copy) {
        Ok(fixed) => fixed,
        Err(e) => {
            let _ = writeln!(
                log,
                "Starting the hub from {}, since it couldn't go where it's started from: {e}",
                copy.display()
            );
            copy
        }
    }
}

/// One that's absolute already is left as it is.
fn whole(path: &Path) -> io::Result<PathBuf> {
    if path.is_absolute() {
        return Ok(path.to_path_buf());
    }
    std::path::absolute(path)
        .map_err(|e| io::Error::new(e.kind(), format!("finding {} from here: {e}", path.display())))
}
