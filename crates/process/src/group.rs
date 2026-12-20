use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::process::{Child, Command};

use crate::sys;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    Hangup,
    Interrupt,
    Terminate,
    Kill,
}

/// Needed for [`signal_group`] to reach what `command` starts. Nothing sent to this process's group or terminal reaches
/// it.
pub fn own_group(command: &mut Command) {
    sys::own_group(command);
}

/// `leader` has to have been started as a group leader. A PID that would reach every process, or this process's group,
/// is left alone. On Windows every signal ends `leader` and everything it started at once.
pub fn signal_group(leader: u32, signal: Signal) {
    sys::signal_group(leader, signal);
}

/// A program to start that outlives this process, out of reach of closing this one's terminal or console.
pub struct Detached(Command);

impl Detached {
    /// On Unix `starter`, a daemon of this build, starts `program` in a new session, so this process doesn't fork. On
    /// Windows it leaves this process's job object only if the job allows it, and this runs
    /// [`keep_stdio_from_children`](crate::keep_stdio_from_children), which reaches all this process starts from then
    /// on. Nothing there runs `starter`.
    pub fn new(starter: &Path, program: &Path) -> Self {
        Self(sys::detached(starter, program))
    }

    /// Where the program's arguments, environment, folder and stdio are set.
    pub fn command(&mut self) -> &mut Command {
        &mut self.0
    }

    /// Returns once nothing that ends this process's session can reach the program, so this process can end at once.
    /// On Unix that's once it leads its session, or has ended, a moment after the starter starts.
    pub fn spawn(&mut self) -> io::Result<Child> {
        sys::spawn_detached(&mut self.0)
    }
}

/// The group can outlast its leader. `false` for a PID that would ask of every process, or this process's group.
#[cfg(unix)]
pub fn group_running(leader: u32) -> bool {
    sys::group_running(leader)
}

/// The daemon's role that starts a program in a new session on Unix, which runs [`exec_in_session`]: a terminal's
/// shell, on its PTY, and a program [`Detached`] starts.
pub const STARTS_IN_A_SESSION: &str = "start-in-session";

/// What the daemon's [`STARTS_IN_A_SESSION`] role runs, given its arguments after `--`, as `OnPty` and [`Detached`]
/// write them: the program they name, in place of this process, as the leader of a new session, whose controlling
/// terminal is stdin's when it's started on a PTY. It's left no descriptor but stdin, stdout and stderr, no signal
/// blocked, and every signal at its default. Returns only if it can't, which on Windows is always, since nothing there
/// starts the role.
pub fn exec_in_session(asked: &[OsString]) -> io::Error {
    sys::exec_in_session(asked)
}
