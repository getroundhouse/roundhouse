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
