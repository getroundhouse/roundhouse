use std::ffi::OsString;
use std::io;
use std::os::unix::process::CommandExt as _;
use std::process::Command;

use super::asked::{self, Place};

/// `TIOCSCTTY` as `ioctl` takes it, which a Mac names as an `unsigned int`.
#[cfg(target_os = "macos")]
const TAKE_AS_TERMINAL: libc::c_ulong = libc::TIOCSCTTY as libc::c_ulong;
#[cfg(target_os = "linux")]
const TAKE_AS_TERMINAL: libc::Ioctl = libc::TIOCSCTTY;

/// Where this process's open descriptors are listed. Linux's `/dev/fd` is only a link to this, which something else
/// has to make.
#[cfg(target_os = "linux")]
const OPEN_DESCRIPTORS: &str = "/proc/self/fd";
#[cfg(target_os = "macos")]
const OPEN_DESCRIPTORS: &str = "/dev/fd";

/// Runs the program `asked` names in place of this process, as the leader of a new session, whose controlling terminal
/// is stdin's when it's started on a PTY. It's left no descriptor but stdin, stdout and stderr, no signal blocked, and
/// every signal at its default.
pub(crate) fn exec_in_session(asked: &[OsString]) -> io::Error {
    let Some(asked) = asked::read(asked) else {
        return io::Error::new(io::ErrorKind::InvalidInput, "not asked as `OnPty` or `Detached` asks");
    };
    if let Err(e) = lead_a_session(asked.place) {
        return e;
    }
    close_on_exec_all_but_stdio();
    crate::unblock_signals();
    every_signal_at_its_default();
    Command::new(asked.program).arg0(asked.arg0).args(asked.args).exec()
}

fn lead_a_session(place: Place) -> io::Result<()> {
    // SAFETY: setsid touches no memory.
    if unsafe { libc::setsid() } == -1 {
        return Err(failed("leading a session", &io::Error::last_os_error()));
    }
    match place {
        Place::OnPty => take_stdin_as_terminal(),
        Place::Detached => Ok(()),
    }
}

fn take_stdin_as_terminal() -> io::Result<()> {
    // SAFETY: TIOCSCTTY reads only its int, and writes nothing.
    if unsafe { libc::ioctl(libc::STDIN_FILENO, TAKE_AS_TERMINAL, 0) } == -1 {
        return Err(failed("taking the PTY as the session's terminal", &io::Error::last_os_error()));
    }
    Ok(())
}

/// Rust marks every descriptor it opens to close as a program runs, but another library in the process that started
/// this may not have. Where they can't be listed, they're left as they are, rather than not start the program at all.
fn close_on_exec_all_but_stdio() {
    let Ok(open) = std::fs::read_dir(OPEN_DESCRIPTORS) else { return };
    let open: Vec<libc::c_int> = open.filter_map(|fd| fd.ok()?.file_name().to_str()?.parse().ok()).collect();
    for fd in open.into_iter().filter(|fd| *fd > libc::STDERR_FILENO) {
        // SAFETY: it changes only the descriptor's flags, and refuses one that isn't open, as the folder's isn't now.
        unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
    }
}

/// The standard signals, below 32 on both systems, but for SIGKILL and SIGSTOP, which always are. One ignored here
/// stays ignored through `exec`, as SIGPIPE is in every Rust program.
fn every_signal_at_its_default() {
    for signal in (1..32).filter(|signal| ![libc::SIGKILL, libc::SIGSTOP].contains(signal)) {
        // SAFETY: it sets only how the signal is handled, and refuses one there isn't.
        unsafe { libc::signal(signal, libc::SIG_DFL) };
    }
}

fn failed(what: &str, e: &io::Error) -> io::Error {
    io::Error::new(e.kind(), format!("{what}: {e}"))
}
