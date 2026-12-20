use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::OsStringExt as _;
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

use windows_sys::Win32::Foundation::{
    FILETIME, HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, SetHandleInformation, WAIT_TIMEOUT,
};
use windows_sys::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::JobObjects::{
    JOB_OBJECT_LIMIT_BREAKAWAY_OK, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    QueryInformationJobObject,
};
use windows_sys::Win32::System::Threading::{
    CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, GetProcessTimes, OpenProcess,
    PROCESS_ACCESS_RIGHTS, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
};

use crate::{RunningProgram, Signal};

/// The System Idle Process is 0 and System is 4, and both are the parent of much that isn't theirs to end.
const LAST_SYSTEM_PID: u32 = 4;

const ENDED_EXIT_CODE: u32 = 1;

/// Windows only starts ending a process when asked, and it almost always goes within a few milliseconds. One that takes
/// longer is left to finish, so a stop isn't held up.
pub(crate) const ENDING_WAIT_MS: u32 = 200;

/// A process held open, so its PID can't go to another process meanwhile.
struct Process {
    pid: u32,
    handle: OwnedHandle,
    /// In 100 ns ticks since 1601, as Windows counts.
    started: u64,
    cpu: crate::CpuTime,
}

impl Process {
    fn open(pid: u32, access: PROCESS_ACCESS_RIGHTS) -> Option<Self> {
        // SAFETY: OpenProcess takes any PID, and returns a new handle or null.
        let raw = unsafe { OpenProcess(access | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, 0, pid) };
        if raw.is_null() {
            return None;
        }
        // SAFETY: `raw` is an open handle that nothing else owns.
        let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
        // An exited process can still be opened while anything holds a handle to it, and it's signalled only once
        // it has exited.
        // SAFETY: `handle` is open, with the right to wait on it.
        if unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) } != WAIT_TIMEOUT {
            return None;
        }
        let mut times = [FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 }; 4];
        let [created, exited, kernel, user] = &mut times;
        // SAFETY: `handle` is open, with the right to query it, and each pointer is to a FILETIME that outlives
        // the call.
        if unsafe { GetProcessTimes(handle.as_raw_handle(), created, exited, kernel, user) } == 0 {
            return None;
        }
        let ticks = |time: &FILETIME| u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime);
        let started = ticks(created);
        // FILETIME counts 100 ns intervals.
        let time = |value| std::time::Duration::from_secs(ticks(value)).checked_div(10_000_000);
        let cpu = crate::CpuTime { user: time(user)?, system: time(kernel)? };
        Some(Self { pid, handle, started, cpu })
    }

    /// Waits a moment for it to be gone, since until then it can still start another process.
    fn end(&self) {
        // SAFETY: `handle` is open, with the rights to terminate and to wait, and neither call touches memory.
        unsafe {
            TerminateProcess(self.handle.as_raw_handle(), ENDED_EXIT_CODE);
            WaitForSingleObject(self.handle.as_raw_handle(), ENDING_WAIT_MS);
        }
    }

    fn program(&self) -> Option<PathBuf> {
        let mut path = vec![0u16; LONGEST_PATH];
        let mut length = u32::try_from(path.len()).ok()?;
        // SAFETY: `handle` is open, with the right to query it. `path` has room for `length` characters, which the
        // call writes no more than, and `length` outlives the call, which writes how many it wrote there.
        let found = unsafe {
            QueryFullProcessImageNameW(
                self.handle.as_raw_handle(),
                PROCESS_NAME_WIN32,
                path.as_mut_ptr(),
                &raw mut length,
            )
        };
        if found == 0 {
            return None;
        }
        path.truncate(usize::try_from(length).ok()?);
        Some(PathBuf::from(OsString::from_wide(&path)))
    }
}

pub(crate) fn measure(record: &crate::ProcessRecord) -> Option<crate::Usage> {
    use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    let process = Process::open(record.pid, 0)?;
    if process.started.to_string() != record.started {
        return None;
    }
    let size = u32::try_from(size_of::<PROCESS_MEMORY_COUNTERS>()).ok()?;
    let mut counters = PROCESS_MEMORY_COUNTERS { cb: size, ..Default::default() };
    // SAFETY: the open handle and writable counters live through the call. Size is the buffer size.
    let ok = unsafe { GetProcessMemoryInfo(process.handle.as_raw_handle(), &raw mut counters, size) };
    let resident_bytes = (ok != 0).then(|| u64::try_from(counters.WorkingSetSize).ok()).flatten();
    Some(crate::Usage { cpu: Some(process.cpu), resident_bytes })
}

const LONGEST_PATH: usize = 32_768;

pub(crate) fn running_programs() -> Vec<RunningProgram> {
    let running = parents().into_iter().map(|(pid, _)| pid).filter(|pid| *pid > LAST_SYSTEM_PID);
    running.filter_map(|pid| Some(RunningProgram { pid, program: Process::open(pid, 0)?.program()? })).collect()
}

/// Only Ctrl-C and Ctrl-Break know about a group on Windows, and this keeps the console's Ctrl-C from it.
pub(crate) fn own_group(command: &mut Command) {
    command.creation_flags(CREATE_NEW_PROCESS_GROUP);
}

pub(crate) fn signal_group(leader: u32, signal: Signal) {
    match signal {
        Signal::Hangup | Signal::Interrupt | Signal::Terminate | Signal::Kill => end_tree(leader),
    }
}

/// Starts `program` with a new console, but no window, since without one everything it starts would open a console
/// window each. Windows starts a process without forking this one, so it needs no `starter`.
pub(crate) fn detached(_starter: &Path, program: &Path) -> Command {
    let mut command = Command::new(program);
    let leaves = if job_lets_children_leave() { CREATE_BREAKAWAY_FROM_JOB } else { 0 };
    command.creation_flags(CREATE_NO_WINDOW | leaves);
    keep_stdio_from_children();
    command
}

/// It's apart from this process as it's created.
pub(crate) fn spawn_detached(command: &mut Command) -> io::Result<Child> {
    command.spawn()
}

/// Nothing runs it, since Windows starts a process apart from this one, or on a pseudoconsole, as it creates it.
pub(crate) fn exec_in_session(_asked: &[OsString]) -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, "Windows has no session to lead")
}

/// Starting a child that asks to leave a job that doesn't allow it fails, as under Cargo.
fn job_lets_children_leave() -> bool {
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    let Ok(size) = u32::try_from(size_of_val(&limits)) else { return false };
    // SAFETY: a null job is this process's job. The call writes no more than `size` bytes to `limits`, which outlives
    // it, and nothing to the null length.
    let read = unsafe {
        QueryInformationJobObject(
            std::ptr::null_mut(),
            JobObjectExtendedLimitInformation,
            (&raw mut limits).cast(),
            size,
            std::ptr::null_mut(),
        )
    };
    read != 0 && limits.BasicLimitInformation.LimitFlags & JOB_OBJECT_LIMIT_BREAKAWAY_OK != 0
}

pub(crate) fn without_window(command: &mut Command) {
    command.creation_flags(CREATE_NO_WINDOW);
}

pub(crate) fn keep_stdio_from_children() {
    for which in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // SAFETY: GetStdHandle takes any of the three and touches no memory. It returns a handle, or null or
        // INVALID_HANDLE_VALUE for a process without that one.
        keep_from_children(unsafe { GetStdHandle(which) });
    }
}

fn keep_from_children(handle: HANDLE) {
    // SAFETY: SetHandleInformation takes any value as a handle, failing for one that isn't, and touches no memory.
    unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0) };
}

pub(crate) fn start_time(pid: u32) -> Option<String> {
    Process::open(pid, 0).map(|process| process.started.to_string())
}

pub(crate) fn started_at(pid: u32, started: &str) -> bool {
    start_time(pid).as_deref() == Some(started)
}

/// Looks again after each round, since a process can start another before it's gone. A parent's PID stays on its
/// children after it exits, and can go to another process, so a child counts only if it started after a parent held
/// open. A descendant whose own parent has exited isn't found.
fn end_tree(leader: u32) {
    if leader <= LAST_SYSTEM_PID {
        return;
    }
    let Some(leader) = Process::open(leader, PROCESS_TERMINATE) else {
        return;
    };
    leader.end();
    let mut tree = vec![leader];
    let mut ended = 0;
    while ended < tree.len() {
        ended = tree.len();
        for (pid, parent) in parents() {
            let started_by = tree.iter().find(|process| process.pid == parent).map(|process| process.started);
            if let Some(parent_started) = started_by
                && tree.iter().all(|process| process.pid != pid)
                && let Some(child) = Process::open(pid, PROCESS_TERMINATE)
                && child.started >= parent_started
            {
                child.end();
                tree.push(child);
            }
        }
    }
}

/// `(pid, parent)` for every running process.
fn parents() -> Vec<(u32, u32)> {
    // SAFETY: the call takes no pointers, and returns a new handle or INVALID_HANDLE_VALUE.
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if raw == INVALID_HANDLE_VALUE {
        return Vec::new();
    }
    // SAFETY: `raw` is an open handle that nothing else owns.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(raw) };
    // SAFETY: PROCESSENTRY32W is integers and an array of them, for which all zeroes is a value.
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = u32::try_from(size_of::<PROCESSENTRY32W>()).unwrap_or_default();
    let mut found = Vec::new();
    // SAFETY: `snapshot` is open, and `entry` outlives each call and says its own size, as they require.
    let mut more = unsafe { Process32FirstW(snapshot.as_raw_handle(), &raw mut entry) };
    while more != 0 {
        found.push((entry.th32ProcessID, entry.th32ParentProcessID));
        // SAFETY: as for the first.
        more = unsafe { Process32NextW(snapshot.as_raw_handle(), &raw mut entry) };
    }
    found
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead as _, BufReader, Read as _};
    use std::process::Stdio;
    use std::time::Duration;

    use windows_sys::Win32::Foundation::{GetHandleInformation, WAIT_OBJECT_0};

    use super::*;

    /// An older process can name a previous owner of the leader's PID as its parent. Hold the actual children
    /// open so a new process can't take a child's PID while the test waits.
    fn children_of(leader: &Process) -> Vec<Process> {
        parents()
            .into_iter()
            .filter(|(_, parent)| *parent == leader.pid)
            .filter_map(|(pid, _)| Process::open(pid, 0))
            .filter(|child| child.started >= leader.started)
            .collect()
    }

    #[test]
    fn ending_a_tree_reaches_what_the_leader_started() {
        let mut command = Command::new("cmd");
        command.args(["/c", "ping -n 60 127.0.0.1"]).stdout(Stdio::piped());
        own_group(&mut command);
        let mut leader = command.spawn().unwrap();
        // A console's own process can be the leader's child too, so every child counts.
        let mut line = String::new();
        let mut output = BufReader::new(leader.stdout.take().unwrap());
        output.read_line(&mut line).unwrap();
        let mut children = children_of(&Process::open(leader.id(), 0).unwrap());
        let ping = children.iter().any(|child| {
            child
                .program()
                .is_some_and(|path| path.file_name().is_some_and(|name| name.eq_ignore_ascii_case("ping.exe")))
        });

        signal_group(leader.id(), Signal::Terminate);

        assert_eq!(leader.wait().unwrap().code(), i32::try_from(ENDED_EXIT_CODE).ok());
        assert!(ping, "no ping child after printing {line:?}");
        waiting::thread::until_or_say(
            Duration::from_secs(5),
            "the leader's children to exit",
            &mut children,
            |left| {
                left.retain(|child| {
                    // SAFETY: Each child has an open handle with the right to wait on it.
                    unsafe { WaitForSingleObject(child.handle.as_raw_handle(), 0) != WAIT_OBJECT_0 }
                });
                left.is_empty()
            },
            |left| {
                let running: Vec<_> = left.iter().map(|child| (child.pid, child.started, child.program())).collect();
                format!("still running (pid, start time, program): {running:?}")
            },
        );
    }

    #[test]
    fn a_pipe_kept_from_children_ends_when_its_owner_lets_go() {
        let (mut reader, writer) = std::io::pipe().unwrap();
        // Passed on to children, as a process's own output is when it was started with it.
        // SAFETY: `writer` is an open handle, and the call touches no memory.
        unsafe { SetHandleInformation(writer.as_raw_handle(), HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) };
        keep_from_children(writer.as_raw_handle());
        let mut command = Command::new("cmd");
        command.args(["/c", "ping -n 30 127.0.0.1"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        own_group(&mut command);
        let mut started = command.spawn().unwrap();

        drop(writer);

        let (ended, end) = std::sync::mpsc::channel();
        std::thread::spawn(move || ended.send(reader.read_to_end(&mut Vec::new()).is_ok()));
        let read = end.recv_timeout(Duration::from_secs(10));
        signal_group(started.id(), Signal::Kill);
        started.wait().unwrap();
        assert_eq!(read, Ok(true), "what this process started still holds the pipe");
    }

    #[test]
    fn what_this_process_starts_after_detaching_one_gets_none_of_its_output() {
        // SAFETY: GetStdHandle takes any of the three and touches no memory.
        let output = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
        assert!(!output.is_null() && output != INVALID_HANDLE_VALUE, "this test has no output handle");
        // SAFETY: `output` is this process's open output, and the call touches no memory.
        let marked = unsafe { SetHandleInformation(output, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) };
        assert_ne!(marked, 0, "its output couldn't be passed on");

        detached(Path::new("unused"), Path::new("cmd"));

        let mut flags = 0;
        // SAFETY: `output` is open, and `flags` is somewhere for the answer to go.
        let read = unsafe { GetHandleInformation(output, &raw mut flags) };
        assert_ne!(read, 0, "its output's flags couldn't be read");
        assert_eq!(flags & HANDLE_FLAG_INHERIT, 0, "what this process starts would still get its output");
    }

    #[test]
    fn the_system_and_a_pid_nothing_has_are_left_alone() {
        signal_group(0, Signal::Kill);
        signal_group(4, Signal::Kill);
        signal_group(u32::MAX, Signal::Kill);
    }
}
