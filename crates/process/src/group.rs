use std::ffi::OsString;
use std::io;
use std::process::Command;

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

/// Makes `command` outlive this process, out of reach of closing this one's terminal or console. On Unix it leads a
/// new process group. On Windows it leaves this process's job object only if the job allows it, and it runs
/// [`keep_stdio_from_children`](crate::keep_stdio_from_children), which reaches all this process starts from then on.
pub fn detach(command: &mut Command) {
    sys::detach(command);
}

/// The group can outlast its leader. `false` for a PID that would ask of every process, or this process's group.
#[cfg(unix)]
pub fn group_running(leader: u32) -> bool {
    sys::group_running(leader)
}

/// The daemon's role that a worker starts a terminal's shell through on Unix, which runs [`exec_in_session`].
pub const STARTS_IN_A_SESSION: &str = "start-in-session";

/// What the daemon's [`STARTS_IN_A_SESSION`] role runs, given its arguments after `--`, as `OnPty` writes them: the
/// program they name, in place of this process, as the leader of a new session whose controlling terminal is stdin's,
/// which is a PTY. It's left no descriptor but stdin, stdout and stderr, no signal blocked, and every signal at its
/// default. Returns only if it can't, which on Windows is always, since a program there is put on its pseudoconsole as
/// it's created.
pub fn exec_in_session(asked: &[OsString]) -> io::Error {
    sys::exec_in_session(asked)
}
