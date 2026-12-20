use std::ffi::{CString, OsStr, OsString};
use std::fs::File;
use std::io;
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, AsRawFd as _, BorrowedFd, FromRawFd as _, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::process::ExitStatusExt as _;
use std::path::Path;
use std::process::ExitStatus;

use super::program::{PipeNumbers, Pipes};
use crate::{Environment, TakesEnvironment};

const READS: RawFd = 3;
const WRITES: RawFd = 4;

/// Every descriptor but those put in place is closed in the program, on a Mac. Elsewhere every descriptor Rust opens is
/// closed on `exec` already.
#[cfg(target_os = "macos")]
const CLOSE_THE_REST: libc::c_int = libc::POSIX_SPAWN_CLOEXEC_DEFAULT;
/// Only a Mac can close every other descriptor. Every one Rust opens here is closed on `exec` already.
#[cfg(not(target_os = "macos"))]
const CLOSE_THE_REST: libc::c_int = 0;

pub(super) struct Started {
    pid: libc::pid_t,
}

impl Started {
    pub(super) fn id(&self) -> u32 {
        self.pid.cast_unsigned()
    }

    pub(super) fn wait(self) -> io::Result<ExitStatus> {
        let mut status = 0;
        loop {
            // SAFETY: `status` outlives the call, which writes only it.
            if unsafe { libc::waitpid(self.pid, &raw mut status, 0) } != -1 {
                return Ok(ExitStatus::from_raw(status));
            }
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
        }
    }
}

pub(super) fn start(
    program: &Path,
    args: impl FnOnce(PipeNumbers) -> Vec<OsString>,
    environment: &Environment,
    stderr: Option<File>,
) -> io::Result<(Started, Pipes)> {
    let (program_reads, to_program) = io::pipe()?;
    let (from_program, program_writes) = io::pipe()?;
    // Above 4, so putting one in place as 3 or 4 can't close the other, or leave it as it is and closed on `exec`.
    let program_reads = above_its_pipes(program_reads.as_fd())?;
    let program_writes = above_its_pipes(program_writes.as_fd())?;
    let stderr = stderr.map(|file| above_its_pipes(file.as_fd())).transpose()?;
    let path = c_string(program.as_os_str())?;
    let mut command_line = vec![path.clone()];
    for arg in args(PipeNumbers { reads: READS.cast_unsigned(), writes: WRITES.cast_unsigned() }) {
        command_line.push(c_string(&arg)?);
    }
    let mut variables = Variables(std::env::vars_os().collect());
    environment.apply(&mut variables);
    let environment = variables.0.into_iter().map(|(name, value)| c_string(&[name, value].join(OsStr::new("="))));
    let environment = environment.collect::<io::Result<Vec<_>>>()?;

    let mut actions = FileActions::new()?;
    actions.put(&program_reads, READS)?;
    actions.put(&program_writes, WRITES)?;
    actions.open_nothing(libc::STDIN_FILENO, libc::O_RDONLY)?;
    actions.open_nothing(libc::STDOUT_FILENO, libc::O_WRONLY)?;
    match &stderr {
        Some(stderr) => actions.put(stderr, libc::STDERR_FILENO)?,
        None => actions.open_nothing(libc::STDERR_FILENO, libc::O_WRONLY)?,
    }
    let attributes = Attributes::new()?;
    let pid = spawn(&path, &actions, &attributes, &command_line, &environment)?;
    Ok((Started { pid }, Pipes { to_program, from_program }))
}

fn spawn(
    path: &CString,
    actions: &FileActions,
    attributes: &Attributes,
    argv: &[CString],
    envp: &[CString],
) -> io::Result<libc::pid_t> {
    let pointers = |strings: &[CString]| -> Vec<*mut libc::c_char> {
        strings.iter().map(|string| string.as_ptr().cast_mut()).chain([std::ptr::null_mut()]).collect()
    };
    let (argv, envp) = (pointers(argv), pointers(envp));
    let mut pid = 0;
    // SAFETY: every pointer is to a value that outlives the call: the strings, the arrays of them, which end in null as
    // `posix_spawn` needs, and the initialized actions and attributes. It writes only `pid`.
    let failed = unsafe {
        libc::posix_spawn(
            &raw mut pid,
            path.as_ptr(),
            actions.as_ptr(),
            attributes.as_ptr(),
            argv.as_ptr(),
            envp.as_ptr(),
        )
    };
    if failed == 0 { Ok(pid) } else { Err(io::Error::from_raw_os_error(failed)) }
}

/// The names and values the program is given, as `posix_spawn` takes them.
struct Variables(Vec<(OsString, OsString)>);

impl TakesEnvironment for Variables {
    fn take_out(&mut self, name: &OsStr) {
        self.0.retain(|(had, _)| had != name);
    }

    /// In place of any of the same name, since a program reads the first of two that share one.
    fn give(&mut self, name: &OsStr, value: &OsStr) {
        self.take_out(name);
        self.0.push((name.to_os_string(), value.to_os_string()));
    }

    fn inherit_nothing(&mut self) {
        self.0.clear();
    }
}

fn above_its_pipes(fd: BorrowedFd<'_>) -> io::Result<OwnedFd> {
    // SAFETY: fcntl(2) with F_DUPFD_CLOEXEC reads no memory, and returns a new descriptor or -1.
    let copy = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_DUPFD_CLOEXEC, WRITES + 1) };
    if copy == -1 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `copy` is a new descriptor that nothing else owns.
    Ok(unsafe { OwnedFd::from_raw_fd(copy) })
}

fn c_string(text: &OsStr) -> io::Result<CString> {
    CString::new(text.as_bytes()).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "a NUL in an argument"))
}

fn checked(returned: libc::c_int) -> io::Result<()> {
    if returned == 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(returned)) }
}

/// What's done to the program's descriptors before it runs.
struct FileActions(Box<MaybeUninit<libc::posix_spawn_file_actions_t>>);

impl FileActions {
    fn new() -> io::Result<Self> {
        let mut actions = Box::new(MaybeUninit::uninit());
        // SAFETY: it initializes the value it's given, which is boxed, so it stays where it was initialized.
        checked(unsafe { libc::posix_spawn_file_actions_init(actions.as_mut_ptr()) })?;
        Ok(Self(actions))
    }

    /// The descriptor has to outlive the spawn, which copies it into place then.
    fn put(&mut self, fd: &OwnedFd, at: RawFd) -> io::Result<()> {
        // SAFETY: the actions were initialized in `new`, and only record the two numbers.
        checked(unsafe { libc::posix_spawn_file_actions_adddup2(self.0.as_mut_ptr(), fd.as_raw_fd(), at) })
    }

    fn open_nothing(&mut self, at: RawFd, flags: libc::c_int) -> io::Result<()> {
        // SAFETY: the actions were initialized in `new`, and copy the path, which ends in NUL.
        checked(unsafe {
            libc::posix_spawn_file_actions_addopen(self.0.as_mut_ptr(), at, c"/dev/null".as_ptr(), flags, 0)
        })
    }

    fn as_ptr(&self) -> *const libc::posix_spawn_file_actions_t {
        self.0.as_ptr()
    }
}

impl Drop for FileActions {
    fn drop(&mut self) {
        // SAFETY: they were initialized in `new`, and aren't used again.
        unsafe { libc::posix_spawn_file_actions_destroy(self.0.as_mut_ptr()) };
    }
}

/// A new process group, no signal blocked, and every signal at its default, since a child keeps what its starter
/// blocked and ignored, as `docs/reference/starting-processes.md` says.
struct Attributes(Box<MaybeUninit<libc::posix_spawnattr_t>>);

impl Attributes {
    fn new() -> io::Result<Self> {
        let mut attributes = Box::new(MaybeUninit::uninit());
        // SAFETY: it initializes the value it's given, which is boxed, so it stays where it was initialized.
        checked(unsafe { libc::posix_spawnattr_init(attributes.as_mut_ptr()) })?;
        let mut made = Self(attributes);
        let flags = libc::POSIX_SPAWN_SETPGROUP | libc::POSIX_SPAWN_SETSIGMASK | libc::POSIX_SPAWN_SETSIGDEF;
        let flags = libc::c_short::try_from(flags | CLOSE_THE_REST)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "spawn flags past a short"))?;
        let (mut none, mut all) = (MaybeUninit::<libc::sigset_t>::uninit(), MaybeUninit::<libc::sigset_t>::uninit());
        let attributes = made.0.as_mut_ptr();
        // SAFETY: the attributes were initialized above, the sets are initialized before they're read, and each call
        // copies what it's given.
        unsafe {
            libc::sigemptyset(none.as_mut_ptr());
            libc::sigfillset(all.as_mut_ptr());
            checked(libc::posix_spawnattr_setflags(attributes, flags))?;
            checked(libc::posix_spawnattr_setpgroup(attributes, 0))?;
            checked(libc::posix_spawnattr_setsigmask(attributes, none.as_ptr()))?;
            checked(libc::posix_spawnattr_setsigdefault(attributes, all.as_ptr()))?;
        }
        Ok(made)
    }

    fn as_ptr(&self) -> *const libc::posix_spawnattr_t {
        self.0.as_ptr()
    }
}

impl Drop for Attributes {
    fn drop(&mut self) {
        // SAFETY: they were initialized in `new`, and aren't used again.
        unsafe { libc::posix_spawnattr_destroy(self.0.as_mut_ptr()) };
    }
}
