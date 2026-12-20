use std::ffi::{OsStr, OsString};
use std::fs::OpenOptions;
use std::io;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use super::asked::{self, Place};
use crate::TakesEnvironment;

/// Longer than the starter takes to lead its session on a machine that isn't stalled.
const LEADING_LIMIT: Duration = Duration::from_secs(30);

/// A program to start on a PTY. It's given the environment and folder set on this.
pub struct OnPty(Command);

impl OnPty {
    /// `starter` is the daemon, and `pty` the path of the PTY's secondary side.
    pub fn new(starter: &Path, pty: &Path) -> io::Result<Self> {
        // Never this process's controlling terminal, as it would be were this a session's leader without one, as a
        // detached worker is.
        let secondary = OpenOptions::new().read(true).write(true).custom_flags(libc::O_NOCTTY).open(pty)?;
        let mut command = Command::new(starter);
        command.stdin(secondary.try_clone()?).stdout(secondary.try_clone()?).stderr(secondary);
        Ok(Self(command))
    }

    pub fn current_dir(&mut self, dir: &Path) {
        self.0.current_dir(dir);
    }

    /// What the program has for `name`: what this sets, or else this process's, unless this takes it out.
    pub fn var(&self, name: &str) -> Option<OsString> {
        match self.0.get_envs().find(|(set, _)| *set == name) {
            Some((_, value)) => value.map(OsStr::to_os_string),
            None => std::env::var_os(name),
        }
    }

    /// Returns once the daemon leads the program's session, or has ended. It then runs `program`, named `arg0`, in its
    /// place, as [`exec_in_session`](crate::exec_in_session) says.
    pub fn spawn(mut self, program: &Path, arg0: &OsStr) -> io::Result<Child> {
        self.0.args(asked::asking(Place::OnPty, program, arg0));
        spawn_leading(&mut self.0)
    }
}

/// `starter` is the daemon, which runs `program`, named for its path, in place of itself.
pub(crate) fn detached(starter: &Path, program: &Path) -> Command {
    let mut command = Command::new(starter);
    command.args(asked::asking(Place::Detached, program, program.as_os_str()));
    command
}

/// Starts the daemon in its role, and waits for it to lead its session, or to end. Until then a signal sent to the
/// session's group reaches nothing, and the daemon is still in this process's session, which can end everything in it
/// as this process ends, as a sandbox does. One that hasn't by `LEADING_LIMIT` is ended.
#[expect(
    clippy::disallowed_methods,
    reason = "the pace this looks at whether the starter leads its session yet, which it tells nothing else"
)]
pub(crate) fn spawn_leading(command: &mut Command) -> io::Result<Child> {
    let mut started = command.spawn()?;
    let pid = libc::pid_t::try_from(started.id()).map_err(io::Error::other)?;
    let deadline = Instant::now() + LEADING_LIMIT;
    // SAFETY: getsid takes any PID, and touches no memory.
    while unsafe { libc::getsid(pid) } != pid && started.try_wait()?.is_none() {
        if Instant::now() >= deadline {
            started.kill()?;
            started.wait()?;
            return Err(io::Error::new(io::ErrorKind::TimedOut, "the daemon never led a new session"));
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    Ok(started)
}

impl TakesEnvironment for OnPty {
    fn take_out(&mut self, name: &OsStr) {
        self.0.take_out(name);
    }

    fn give(&mut self, name: &OsStr, value: &OsStr) {
        self.0.give(name, value);
    }

    fn inherit_nothing(&mut self) {
        self.0.inherit_nothing();
    }
}
