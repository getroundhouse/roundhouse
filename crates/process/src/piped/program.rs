use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, PipeReader, PipeWriter};
use std::path::Path;
use std::process::ExitStatus;

use super::sys;

/// Where the program finds its two pipes. On Unix they're always descriptors 3, which it reads, and 4, which it writes.
/// On Windows they're the values of the handles it inherits, which only its arguments can tell it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PipeNumbers {
    pub reads: u32,
    pub writes: u32,
}

/// This process's ends of the program's pipes. Letting go of `to_program` is how the program hears that this process
/// has finished with it.
pub struct Pipes {
    pub to_program: PipeWriter,
    pub from_program: PipeReader,
}

/// A program [`start_piped`] started. Nothing waits for it unless [`Piped::wait`] is called, so whoever starts one
/// waits for it, or it stays a zombie on Unix once it exits.
pub struct Piped {
    id: u32,
    started: sys::Started,
}

impl Piped {
    /// It leads its own process group, so [`signal_group`](crate::signal_group) reaches what it starts too.
    pub fn id(&self) -> u32 {
        self.id
    }

    /// Blocks until it exits.
    pub fn wait(self) -> io::Result<ExitStatus> {
        self.started.wait()
    }
}

/// Starts `program` with `args(numbers)` as its arguments, its stdin and stdout on nothing, and its stderr on `stderr`,
/// or nothing. It gets this process's environment with each name and value in `added`, which replaces one of the same
/// name, as a later one in `added` does. It leads a new process group, and starts with no signal blocked or ignored. On
/// Unix nothing is forked, so it's safe from a process with other threads, as `docs/reference/starting-processes.md`
/// says.
pub fn start_piped(
    program: &Path,
    args: impl FnOnce(PipeNumbers) -> Vec<OsString>,
    added: &[(&OsStr, &OsStr)],
    stderr: Option<File>,
) -> io::Result<(Piped, Pipes)> {
    let (started, pipes) = sys::start(program, args, added, stderr)?;
    Ok((Piped { id: started.id(), started }, pipes))
}
