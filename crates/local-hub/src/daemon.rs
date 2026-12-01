#[cfg(any(test, feature = "testing"))]
use crate::StartedHubs;
use crate::service::{self, Definition, Manager};
use protocol::paths::{DAEMON_NAME, Paths, daemon_file};
use protocol::{Build, StampedBuild};
#[cfg(any(test, feature = "testing"))]
use std::ffi::OsStr;
use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Daemon {
    pub path: PathBuf,
    /// Only the daemon beside a client is known to be the client's build, so one named any other way has none.
    pub build: Option<StampedBuild>,
    /// In place of this process's environment, but for where the hub's data and workspaces are. Only a test gives one.
    pub(super) environment: Option<Vec<(OsString, OsString)>>,
    #[cfg(any(test, feature = "testing"))]
    pub(super) started: Option<StartedHubs>,
    pub(super) service: Option<Definition>,
}

impl Daemon {
    /// `named` is `ROUNDHOUSE_DAEMON_BIN`'s, started where it is. Otherwise it's the daemon beside this binary, whose
    /// build is `build`.
    pub fn find(named: Option<PathBuf>, build: Build) -> io::Result<Self> {
        match named {
            Some(path) => Ok(Self::in_place(path)),
            None => Self::beside(&std::env::current_exe()?, build),
        }
    }

    pub fn in_place(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            build: None,
            environment: None,
            #[cfg(any(test, feature = "testing"))]
            started: None,
            service: Definition::of_this_machine(),
        }
    }

    /// Follows symlinks first, so a hub started through an install's `current` link stays on that version.
    pub(super) fn beside(exe: &Path, build: Build) -> io::Result<Self> {
        Ok(Self { build: build.stamped(), ..Self::in_place(exe.canonicalize()?.with_file_name(daemon_file())) })
    }

    /// Every hub it starts runs in `vars` alone, and it looks for no service where this machine's service manager keeps
    /// one.
    #[cfg(any(test, feature = "testing"))]
    #[must_use]
    pub fn in_environment<'a>(mut self, vars: impl IntoIterator<Item = (&'a OsStr, &'a OsStr)>) -> Self {
        self.environment = Some(vars.into_iter().map(|(name, value)| (name.to_owned(), value.to_owned())).collect());
        self.service = None;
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

    pub(super) fn service_for(&self, data_dir: &Path) -> io::Result<Option<Manager>> {
        service::installed_for(self.service.as_ref(), data_dir)
    }

    fn command(&self, exe: &Path) -> Command {
        let mut command = Command::new(exe);
        if let Some(vars) = &self.environment {
            command.env_clear().envs(vars.iter().map(|(name, value)| (name, value)));
        }
        command
    }

    /// The build's own copy, made the first time it's needed, or else the daemon itself.
    pub(super) fn to_start(&self, paths: &Paths) -> io::Result<PathBuf> {
        let Some(build) = &self.build else {
            return Ok(self.path.clone());
        };
        let copy = paths.hub_copy(build);
        // A copy appears only once it's whole and checked, so one that's there is ready. Another client can still
        // remove it before it starts, which `connect_or_start` allows for.
        if !copy.exists() {
            publish_copy(&self.path, build, &copy).map_err(|e| {
                io::Error::new(e.kind(), format!("copying {} to {}: {e}", self.path.display(), copy.display()))
            })?;
        }
        Ok(copy)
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
    logging::move_aside_if_long(&paths.log);
    let log = private_files::file_options().create(true).append(true).open(&paths.log)?;
    // Whole paths, since the hub doesn't run where this client does. A bare name is looked up on `PATH` instead.
    let exe = daemon.to_start(paths)?;
    #[cfg(windows)]
    let exe = if daemon.build.is_some() { at_fixed_path(paths, exe, &log) } else { exe };
    let exe = if exe.components().count() > 1 { whole(&exe)? } else { exe };
    let data_dir = whole(&paths.data_dir)?;
    let mut command = daemon.command(&exe);
    command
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
    process::detach(&mut command);
    process::run_once_not_busy(|| command.spawn())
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

/// One that's absolute already is left as it's spelled, since a Windows hub's pipe is named for the spelling.
fn whole(path: &Path) -> io::Result<PathBuf> {
    if path.is_absolute() {
        return Ok(path.to_path_buf());
    }
    std::path::absolute(path)
        .map_err(|e| io::Error::new(e.kind(), format!("finding {} from here: {e}", path.display())))
}

/// Links the copy in only once it's whole and checked, so a half-written or wrong copy never runs. A link won't
/// replace a copy another client published first, which a hub may have just started from.
fn publish_copy(original: &Path, build: &StampedBuild, copy: &Path) -> io::Result<()> {
    if let Some(dir) = copy.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let (temporary, file) = create_temporary(copy)?;
    let published = write_executable(original, file).and_then(|()| check_build(&temporary, build)).and_then(|()| {
        match std::fs::hard_link(&temporary, copy) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
            linked => linked,
        }
    });
    let _ = std::fs::remove_file(&temporary);
    published
}

static NEXT_TEMPORARY: AtomicU64 = AtomicU64::new(0);

/// Never opens a file that's there already, as one a client killed mid-copy left, whose process ID this one now has.
fn create_temporary(copy: &Path) -> io::Result<(PathBuf, File)> {
    loop {
        let n = NEXT_TEMPORARY.fetch_add(1, Ordering::Relaxed);
        // Windows runs a file only with its extension, and `check_build` runs it.
        let name = format!("{}{}.{n}{}", temporary_prefix(), std::process::id(), std::env::consts::EXE_SUFFIX);
        let temporary = copy.with_file_name(name);
        match OpenOptions::new().write(true).create_new(true).open(&temporary) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            opened => return opened.map(|file| (temporary, file)),
        }
    }
}

pub(super) fn temporary_prefix() -> String {
    format!(".{DAEMON_NAME}.")
}

/// Copies only the contents, which hold a Mach-O binary's signature, so a quarantine mark on the original doesn't
/// follow. Closes the file, which Linux needs before it will run it.
fn write_executable(original: &Path, mut file: File) -> io::Result<()> {
    io::copy(&mut File::open(original)?, &mut file)?;
    let_run(&file)?;
    // Before it's linked in, so a crash can't leave a partial copy in place.
    file.sync_all()
}

#[cfg(unix)]
fn let_run(file: &File) -> io::Result<()> {
    file.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o755))
}

#[cfg(windows)]
#[expect(clippy::unnecessary_wraps, reason = "it takes the place of Unix's, which can fail")]
fn let_run(_file: &File) -> io::Result<()> {
    Ok(())
}

/// A client still running after an update replaced its install directory finds the new build's daemon beside it.
fn check_build(file: &Path, build: &StampedBuild) -> io::Result<()> {
    process::check_version(file, &protocol::paths::daemon_version_line(build.version()))
}
