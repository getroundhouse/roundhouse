use std::ffi::{OsStr, OsString};
use std::io;
use std::os::unix::process::ExitStatusExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, ExitStatus};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

/// What a shell adds to a signal's number to report a program it ended.
const ENDED_BY_SIGNAL: i32 = 128;

/// The program's PID while it runs, and otherwise 0.
static RUNNING: AtomicI32 = AtomicI32::new(0);
static ASKED_TO_STOP: AtomicBool = AtomicBool::new(false);

/// The program shares this process's group, which launchd ends with it.
pub(crate) fn run(mut asked: impl Iterator<Item = OsString>, home: Option<&OsStr>) -> io::Result<ExitCode> {
    let program = asked.next().ok_or_else(|| io::Error::other("no program to run"))?;
    let program = found(&program, home);
    pass_on_requests_to_stop()?;
    let mut running = Command::new(&program)
        .args(asked)
        .spawn()
        .map_err(|e| io::Error::new(e.kind(), format!("starting {}: {e}", program.display())))?;
    RUNNING.store(running.id().cast_signed(), Ordering::SeqCst);
    // One that arrived before there was a PID to pass it to.
    if ASKED_TO_STOP.load(Ordering::SeqCst) {
        ask_to_stop();
    }
    let ended = running.wait();
    RUNNING.store(0, Ordering::SeqCst);
    Ok(code_of(ended?))
}

/// The desktop app's property list is the same for every user, so it can only name a program from the home directory.
fn found(program: &OsStr, home: Option<&OsStr>) -> PathBuf {
    let program = Path::new(program);
    home.map_or_else(|| program.to_path_buf(), |home| Path::new(home).join(program))
}

fn code_of(ended: ExitStatus) -> ExitCode {
    let code = ended.code().or_else(|| ended.signal().map(|signal| ENDED_BY_SIGNAL + signal));
    code.and_then(|code| u8::try_from(code).ok()).map_or(ExitCode::FAILURE, ExitCode::from)
}

fn pass_on_requests_to_stop() -> io::Result<()> {
    let pass_on: extern "C" fn(libc::c_int) = pass_on;
    // SAFETY: `pass_on` only uses atomics and kill(2), which a signal handler may.
    if unsafe { libc::signal(libc::SIGTERM, pass_on as libc::sighandler_t) } == libc::SIG_ERR {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

extern "C" fn pass_on(_signal: libc::c_int) {
    ASKED_TO_STOP.store(true, Ordering::SeqCst);
    ask_to_stop();
}

fn ask_to_stop() {
    let running = RUNNING.load(Ordering::SeqCst);
    if running > 0 {
        // SAFETY: kill(2) takes any PID and signal, and this one is this process's child.
        unsafe { libc::kill(running, libc::SIGTERM) };
    }
}
