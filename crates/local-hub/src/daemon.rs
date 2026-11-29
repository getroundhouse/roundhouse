use super::old_copies;
#[cfg(any(test, feature = "testing"))]
use crate::StartedHubs;
use client_core::{Connection, Introduction, Result, hub_is_missing};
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
use std::time::{Duration, Instant};

/// Whether [`connect`] starts a hub when none is running.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Starting {
    /// Starts one, as a client does whenever it needs its hub.
    IfNoneRuns,
    /// Starts none, as the app does once someone has stopped its hub, until they start it again. One that's running is
    /// connected to, whoever started it.
    Never,
}

/// Connects, starting a hub first if none is running, as [`connect`] does with [`Starting::IfNoneRuns`].
pub fn connect_or_start(paths: &Paths, daemon: &Daemon, introduction: impl Into<Introduction>) -> Result<Connection> {
    connect(paths, daemon, introduction, Starting::IfNoneRuns)
}

/// Connects to this machine's hub, and starts one first if none is running and `starting` says to, or else fails as
/// connecting does with no hub, which [`hub_is_missing`] tells. The hub is a separate process that outlives this
/// client, which is why closing a client doesn't stop its agents. Once a hub this started is up, it removes the copies
/// of the daemon in the data directory that nothing runs from anymore.
pub fn connect(
    paths: &Paths,
    daemon: &Daemon,
    introduction: impl Into<Introduction>,
    starting: Starting,
) -> Result<Connection> {
    let introduction = introduction.into();
    match Connection::connect(&paths.socket, introduction.clone()) {
        Ok(client) => return Ok(client),
        Err(e) if hub_is_missing(&e) && starting == Starting::IfNoneRuns => {}
        Err(e) => return Err(e),
    }
    if let Err(couldnt) = start_hub(paths, daemon) {
        // Another client may have started one meanwhile, and removed the copy this one was about to start.
        return Connection::connect(&paths.socket, introduction).map_err(|_| couldnt.into());
    }
    let client = connect_once_started(&paths.socket, &introduction)?;
    // A client starts a hub once the one before has gone, as for an update, which is when a copy goes out of use.
    if let Some(build) = &daemon.build {
        old_copies::remove_unused(paths, build);
        #[cfg(windows)]
        super::fixed::remove_leftovers(paths);
    }
    Ok(client)
}

/// Connects to the hub just started at `socket`, waiting for it to listen.
#[expect(
    clippy::disallowed_methods,
    reason = "the pace connecting looks again at while the hub just started begins to listen"
)]
fn connect_once_started(socket: &Path, introduction: &Introduction) -> Result<Connection> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match Connection::connect(socket, introduction.clone()) {
            Ok(client) => return Ok(client),
            Err(e) if hub_is_missing(&e) && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(e) => return Err(e),
        }
    }
}

/// The daemon a client starts a hub from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Daemon {
    pub path: PathBuf,
    /// Which build it is, if it's stamped. Only the daemon beside a client is known to be the client's build, so one
    /// named any other way has none.
    pub build: Option<StampedBuild>,
    /// The whole environment a hub started from it runs in, in place of this process's, but for where its data and
    /// workspaces are. Only a test gives one, through [`Daemon::in_environment`], and a hub otherwise inherits this
    /// process's.
    pub(super) environment: Option<Vec<(OsString, OsString)>>,
    /// Where each hub started from it is kept, for the test that gave it to stop, through [`Daemon::recording`]. The
    /// product leaves a hub running on purpose, and has nothing to keep it for. A test looking for its hubs from outside
    /// could miss one the app starts as it looks, which this can't, since closing it refuses any later one. Only
    /// in a build for tests, unlike `environment`, since it has a type of its own, which the product needn't build.
    #[cfg(any(test, feature = "testing"))]
    pub(super) started: Option<StartedHubs>,
}

impl Daemon {
    /// The one `named` by `ROUNDHOUSE_DAEMON_BIN`, started where it is, or else the one that ships next to this
    /// binary, which is `build`, this binary's.
    pub fn find(named: Option<PathBuf>, build: Build) -> io::Result<Self> {
        match named {
            Some(path) => Ok(Self::in_place(path)),
            None => Self::beside(&std::env::current_exe()?, build),
        }
    }

    /// One started where it is.
    pub fn in_place(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            build: None,
            environment: None,
            #[cfg(any(test, feature = "testing"))]
            started: None,
        }
    }

    /// The one that ships next to `exe`, which is `exe`'s build. Follows symlinks first, so a hub started through an
    /// install's `current` link stays on that version, whichever one the link names later.
    pub(super) fn beside(exe: &Path, build: Build) -> io::Result<Self> {
        Ok(Self { build: build.stamped(), ..Self::in_place(exe.canonicalize()?.with_file_name(daemon_file())) })
    }

    /// The same, but every hub it starts runs in `vars` alone, as `process::testing::WholeEnvironment` gives them, so
    /// a test's hubs, those an app it drives starts again among them, run in the environment the test chose rather than
    /// in this process's.
    #[cfg(any(test, feature = "testing"))]
    #[must_use]
    pub fn in_environment<'a>(mut self, vars: impl IntoIterator<Item = (&'a OsStr, &'a OsStr)>) -> Self {
        self.environment = Some(vars.into_iter().map(|(name, value)| (name.to_owned(), value.to_owned())).collect());
        self
    }

    /// The same, but every hub it starts is kept in `started`, for the test to stop, and once that's closed it starts
    /// none, as [`StartedHubs`] says. A clone of it records into the same.
    #[cfg(any(test, feature = "testing"))]
    #[must_use]
    pub fn recording(mut self, started: &StartedHubs) -> Self {
        self.started = Some(started.clone());
        self
    }

    /// `exe`, to start a hub from, in the environment it's to run in.
    fn command(&self, exe: &Path) -> Command {
        let mut command = Command::new(exe);
        if let Some(vars) = &self.environment {
            command.env_clear().envs(vars.iter().map(|(name, value)| (name, value)));
        }
        command
    }

    /// The file to start a hub from: the build's own copy, made the first time it's needed, or else the daemon itself.
    /// On Windows, [`start_hub`] starts a copy's hub from the fixed path it links the copy to.
    pub(super) fn to_start(&self, paths: &Paths) -> io::Result<PathBuf> {
        let Some(build) = &self.build else {
            return Ok(self.path.clone());
        };
        let copy = paths.hub_copy(build);
        // A copy only appears once it's whole and checked, and nothing replaces it, so one that's there is ready. Another
        // client can still remove it before it's started, which `connect_or_start` allows for.
        if !copy.exists() {
            publish_copy(&self.path, build, &copy).map_err(|e| {
                io::Error::new(e.kind(), format!("copying {} to {}: {e}", self.path.display(), copy.display()))
            })?;
        }
        Ok(copy)
    }
}

/// Starts a hub, which outlives this client, so nothing waits for it.
#[cfg(not(any(test, feature = "testing")))]
pub(super) fn start_hub(paths: &Paths, daemon: &Daemon) -> io::Result<()> {
    spawn_hub(paths, daemon).map(drop)
}

/// Starts a hub, which a test's daemon keeps for the test to stop, and once that's closed starts none, making nothing,
/// not even the hub's data directory, which the test may have removed.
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
        // The hub this client will look for, whatever this process's environment says.
        .env(protocol::paths::ENV_HOME, &data_dir)
        .env(protocol::paths::ENV_WORKSPACES, whole(&paths.workspaces_root)?)
        // Not in this client's directory, which the hub would hold for as long as it runs. Windows won't let a
        // directory be moved or deleted while a process runs in it, and the client's can be a workspace. On Linux, the
        // app that an update opens again runs in the old AppImage's mount, which goes as the app quits, so a hub
        // started there would be left in a directory that's gone.
        .current_dir(&data_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::from(log.try_clone()?))
        .stderr(Stdio::from(log));
    process::detach(&mut command);
    process::run_once_not_busy(|| command.spawn())
        .map_err(|e| io::Error::new(e.kind(), format!("starting {}: {e}", exe.display())))
}

/// The build's `copy` at [`Paths::fixed_hub`], to start the hub from there, or else the copy itself, which only costs
/// the firewall asking again whether it may listen. Why it couldn't goes in the hub's log, which it writes to next.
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

/// `path` from the root down, as this process names it. One that's whole already is left as it's spelled, since a
/// Windows hub's pipe is named for the spelling.
fn whole(path: &Path) -> io::Result<PathBuf> {
    if path.is_absolute() {
        return Ok(path.to_path_buf());
    }
    std::path::absolute(path)
        .map_err(|e| io::Error::new(e.kind(), format!("finding {} from here: {e}", path.display())))
}

/// Writes the copy under a temporary name beside it, checks that it's `build`, and only then links it in as `copy`,
/// so a half-written or wrong copy never runs. A link fails rather than replace a copy that another client published
/// first, which a hub may have just started from.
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

/// Gives each copy in progress a temporary name of its own, so clients copying at once can't write into each other's.
static NEXT_TEMPORARY: AtomicU64 = AtomicU64::new(0);

/// Never opens a file that's there already. One with the same name was left by a client that was killed mid-copy, and
/// whose process ID this one now has.
fn create_temporary(copy: &Path) -> io::Result<(PathBuf, File)> {
    loop {
        let n = NEXT_TEMPORARY.fetch_add(1, Ordering::Relaxed);
        // With the extension Windows wants on a file it runs, which `check_build` does.
        let name = format!("{}{}.{n}{}", temporary_prefix(), std::process::id(), std::env::consts::EXE_SUFFIX);
        let temporary = copy.with_file_name(name);
        match OpenOptions::new().write(true).create_new(true).open(&temporary) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            opened => return opened.map(|file| (temporary, file)),
        }
    }
}

/// What a temporary copy's name starts with, so it's hidden, and never the name of a copy.
pub(super) fn temporary_prefix() -> String {
    format!(".{DAEMON_NAME}.")
}

/// Copies only the contents, so a quarantine mark on the original doesn't follow. A Mach-O binary carries its
/// signature inside. Closes the file, which Linux needs before it will run it.
fn write_executable(original: &Path, mut file: File) -> io::Result<()> {
    io::copy(&mut File::open(original)?, &mut file)?;
    let_run(&file)?;
    // Before it's linked in, so a crash can't leave a copy in place that's missing part of what was written.
    file.sync_all()
}

/// Lets anyone run `file`, as an installed program can be.
#[cfg(unix)]
fn let_run(file: &File) -> io::Result<()> {
    file.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o755))
}

/// Nothing on Windows, which runs a file by its name's extension.
#[cfg(windows)]
#[expect(clippy::unnecessary_wraps, reason = "it takes the place of Unix's, which can fail")]
fn let_run(_file: &File) -> io::Result<()> {
    Ok(())
}

/// The daemon beside a client can be another build: one still running after an update replaced its install directory
/// would find the new build's daemon there.
fn check_build(file: &Path, build: &StampedBuild) -> io::Result<()> {
    process::check_version(file, &protocol::paths::daemon_version_line(build.version()))
}
