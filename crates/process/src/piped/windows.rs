use std::ffi::OsString;
use std::fs::File;
use std::io::{self, PipeReader, PipeWriter};
use std::os::windows::io::{AsRawHandle as _, RawHandle};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};

use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};

use super::program::{PipeNumbers, Pipes};
use crate::Environment;

pub(super) struct Started(Child);

impl Started {
    pub(super) fn id(&self) -> u32 {
        self.0.id()
    }

    pub(super) fn wait(mut self) -> io::Result<ExitStatus> {
        self.0.wait()
    }
}

/// The program's ends are made inheritable only while it's created, and closed here once it has them. Rust gives a
/// program every inheritable handle, so one this process starts at the same moment from another thread gets them too,
/// and holds the pipes open after the program exits. So the program's exit, not its pipes' end, is what says it's
/// gone.
pub(super) fn start(
    program: &Path,
    args: impl FnOnce(PipeNumbers) -> Vec<OsString>,
    environment: &Environment,
    stderr: Option<File>,
) -> io::Result<(Started, Pipes)> {
    let (program_reads, to_program): (PipeReader, PipeWriter) = io::pipe()?;
    let (from_program, program_writes): (PipeReader, PipeWriter) = io::pipe()?;
    let numbers =
        PipeNumbers { reads: value(program_reads.as_raw_handle())?, writes: value(program_writes.as_raw_handle())? };
    let mut command = Command::new(program);
    command.args(args(numbers)).stdin(Stdio::null()).stdout(Stdio::null());
    command.stderr(stderr.map_or_else(Stdio::null, Stdio::from));
    crate::own_group(&mut command);
    environment.apply(&mut command);
    inheritable(program_reads.as_raw_handle())?;
    inheritable(program_writes.as_raw_handle())?;
    let spawned = command.spawn();
    drop((program_reads, program_writes));
    Ok((Started(spawned?), Pipes { to_program, from_program }))
}

/// Windows keeps a handle's value within 32 bits, so a process of either width can be given it.
fn value(handle: RawHandle) -> io::Result<u32> {
    u32::try_from(handle.addr()).map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "a handle past 32 bits"))
}

fn inheritable(handle: RawHandle) -> io::Result<()> {
    // SAFETY: SetHandleInformation takes any value as a handle, failing for one that isn't, and touches no memory.
    let set = unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) };
    if set == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}
