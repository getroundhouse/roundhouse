use std::ffi::{CStr, OsStr};
use std::fs::File;
use std::io::{self, Read as _, Write as _};
use std::os::fd::{AsRawFd as _, FromRawFd as _, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::process::ExitStatusExt as _;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::mpsc;
use std::time::Duration;

use super::OnPty;
use crate::TakesEnvironment as _;
use crate::testing::Example;

static STARTER: Example = Example::new("session_starter");
const LIMIT: Duration = Duration::from_secs(10);

/// The only test in this crate that opens a PTY, since a Mac's `openpty` isn't safe to call from two threads at once.
#[test]
fn a_program_on_a_pty_leads_a_session_on_it_and_has_nothing_else_of_this_process() {
    leads_a_session_on_its_pty();
    has_nothing_else_of_this_process();
}

/// It leads its session once started, so a hangup sent to its group at once reaches it. `cat` never touches its
/// terminal, as a shell may, so it has what it was given. It's started with SIGINT ignored, as what a script starts in
/// the background has it, and blocked, as on the desktop app's thread that starts a hub, so Ctrl-C ends it only if both
/// are undone.
fn leads_a_session_on_its_pty() {
    let (mut primary, pty) = open_pty();
    let dir = tempfile::tempdir().unwrap();
    let starter = ignoring_sigint(dir.path());

    let mut cat = std::thread::scope(|scope| {
        let blocked = scope.spawn(|| {
            block_every_signal();
            start(&starter, &pty, "/bin/cat", &std::env::temp_dir(), &[])
        });
        blocked.join().unwrap()
    });

    let pid = libc::pid_t::try_from(cat.id()).unwrap();
    // SAFETY: getsid takes any PID, and touches no memory.
    let session = unsafe { libc::getsid(pid) };
    let reading = read_all(primary.try_clone().unwrap());
    primary.write_all(b"copied\n").unwrap();
    // The PTY echoes it, and then `cat` copies it.
    until_said(&reading, "`cat` didn't copy what was typed", |said| said.matches("copied").count() == 2);
    // SAFETY: tcgetpgrp only reads the PTY's group.
    let in_front = unsafe { libc::tcgetpgrp(primary.as_raw_fd()) };
    // Ctrl-C, which the PTY turns into SIGINT for the group in front.
    primary.write_all(b"\x03").unwrap();
    waiting::thread::until(LIMIT, "Ctrl-C didn't end it", || cat.try_wait().unwrap().is_some());
    assert_eq!(session, pid, "it didn't lead a session by the time it was started");
    assert_eq!(in_front, pid, "the PTY isn't its controlling terminal");
    assert_eq!(cat.wait().unwrap().signal(), Some(libc::SIGINT));
}

fn has_nothing_else_of_this_process() {
    let (mut primary, pty) = open_pty();
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path().canonicalize().unwrap();
    let other = File::open("/dev/null").unwrap();
    inheritable(other.as_raw_fd());
    let env = [("PATH", "/usr/bin:/bin"), ("MARK", "given")];

    let mut sh = start(&STARTER.path(), &pty, "/bin/sh", &cwd, &env);

    let reading = read_all(primary.try_clone().unwrap());
    // Quoted apart, so what the PTY echoes of the line doesn't match.
    let fd = other.as_raw_fd();
    let line =
        format!("echo \"in:$(pwd -P) mark:$MARK\"; [ -e /dev/fd/{fd} ] && echo fd:op''en || echo fd:clo''sed; exit\n");
    primary.write_all(line.as_bytes()).unwrap();
    let said = until_said(&reading, "it didn't say whether it had the descriptor", |said| {
        said.contains("fd:open") || said.contains("fd:closed")
    });
    sh.wait().unwrap();
    assert!(said.contains(&format!("in:{} mark:given", cwd.display())), "{said}");
    assert!(said.contains("fd:closed"), "it was given another descriptor: {said}");
}

/// Named for its path, as a program started directly is, which is how a hub left running is found by its command line.
#[test]
fn a_detached_program_leads_a_new_session_once_started_named_for_its_path_with_its_arguments() {
    let mut detached = crate::Detached::new(&STARTER.path(), Path::new("/bin/sleep"));
    detached.command().arg("30");

    let mut started = detached.spawn().unwrap();

    let pid = libc::pid_t::try_from(started.id()).unwrap();
    // SAFETY: getsid takes any PID, and 0 for this process, and touches no memory.
    let (session, ours) = unsafe { (libc::getsid(pid), libc::getsid(0)) };
    let run = || {
        let ps = std::process::Command::new("ps").args(["-o", "args=", "-p"]).arg(pid.to_string()).output().unwrap();
        String::from_utf8_lossy(&ps.stdout).trim().to_string()
    };
    // The starter runs it a moment after it leads the session.
    let ran = waiting::thread::until_ok(LIMIT, || {
        let run = run();
        if run.contains(crate::STARTS_IN_A_SESSION) { Err("the starter never ran it") } else { Ok(run) }
    });
    started.kill().unwrap();
    started.wait().unwrap();
    assert_eq!(session, pid, "it didn't lead a session by the time it was started");
    assert_ne!(session, ours, "it's this process's session");
    assert_eq!(ran, "/bin/sleep 30");
}

/// All `reading` has said, once it says what `done` looks for.
fn until_said(reading: &mpsc::Receiver<Vec<u8>>, failure: &str, done: impl Fn(&str) -> bool) -> String {
    let mut said = String::new();
    waiting::thread::until(LIMIT, failure, || {
        said.extend(reading.try_iter().map(|read| String::from_utf8_lossy(&read).into_owned()));
        done(&said)
    });
    said
}

fn start(starter: &Path, pty: &Path, program: &str, cwd: &Path, env: &[(&str, &str)]) -> Child {
    let mut on_pty = OnPty::new(starter, pty).unwrap();
    on_pty.current_dir(cwd);
    on_pty.inherit_nothing();
    for (name, value) in env {
        on_pty.give(OsStr::new(name), OsStr::new(value));
    }
    let name = Path::new(program).file_name().unwrap();
    on_pty.spawn(Path::new(program), name).unwrap()
}

/// The primary side, and the path of the secondary, whose descriptor is closed by then, as a worker's is once its
/// shell has started.
fn open_pty() -> (File, PathBuf) {
    let (mut primary, mut secondary) = (0, 0);
    let (no_name, no_settings, no_size) = (std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
    // SAFETY: it writes only the two descriptors, given no name, settings or size.
    let opened = unsafe { libc::openpty(&raw mut primary, &raw mut secondary, no_name, no_settings, no_size) };
    assert_eq!(opened, 0, "{}", io::Error::last_os_error());
    // SAFETY: openpty opened both, and nothing else owns them.
    let (primary, secondary) = unsafe { (File::from_raw_fd(primary), OwnedFd::from_raw_fd(secondary)) };
    let mut name = [0; 128];
    // SAFETY: it writes no more than the length it's given to `name`, which outlives the call.
    let named = unsafe { libc::ttyname_r(secondary.as_raw_fd(), name.as_mut_ptr(), name.len()) };
    assert_eq!(named, 0, "{}", io::Error::from_raw_os_error(named));
    // SAFETY: ttyname_r wrote a string that ends in NUL within `name`.
    let path = OsStr::from_bytes(unsafe { CStr::from_ptr(name.as_ptr()) }.to_bytes());
    (primary, PathBuf::from(path))
}

fn inheritable(fd: RawFd) {
    // SAFETY: it changes only the flags of the descriptor, which the caller holds.
    assert_eq!(unsafe { libc::fcntl(fd, libc::F_SETFD, 0) }, 0, "{}", io::Error::last_os_error());
}

/// A script in `dir` that runs the starter with SIGINT ignored, which a process passes on to what it runs in its
/// place. This process can't ignore it itself, since that would reach what every other test starts meanwhile.
fn ignoring_sigint(dir: &Path) -> PathBuf {
    let script = dir.join("ignoring-sigint");
    let body = format!("#!/bin/sh\ntrap '' INT\nexec '{}' \"$@\"\n", STARTER.path().display());
    crate::testing::write_program(&script, body).unwrap();
    script
}

/// On this thread only, which what it starts inherits.
fn block_every_signal() {
    let mut all = std::mem::MaybeUninit::<libc::sigset_t>::uninit();
    // SAFETY: `sigfillset` initializes the set it's given, and `pthread_sigmask` changes only this thread's mask.
    unsafe {
        libc::sigfillset(all.as_mut_ptr());
        libc::pthread_sigmask(libc::SIG_SETMASK, all.as_ptr(), std::ptr::null_mut());
    }
}

/// Each part read from `primary` as it comes, until it ends.
fn read_all(mut primary: File) -> mpsc::Receiver<Vec<u8>> {
    let (read, reading) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buffer = [0; 4096];
        while let Ok(count @ 1..) = primary.read(&mut buffer) {
            if read.send(buffer[..count].to_vec()).is_err() {
                return;
            }
        }
    });
    reading
}
