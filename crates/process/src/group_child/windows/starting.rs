use std::io;
use std::os::windows::io::{AsRawHandle as _, BorrowedHandle, FromRawHandle as _, OwnedHandle};
use std::process::ExitStatus;

use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NEW_PROCESS_GROUP, CREATE_SUSPENDED, GetProcessIdOfThread, OpenThread, ResumeThread,
    THREAD_QUERY_LIMITED_INFORMATION, THREAD_SUSPEND_RESUME,
};

use super::Job;

pub struct GroupChild {
    pub(super) child: Child,
    job: Option<Job>,
    pub stdin: Option<ChildStdin>,
    pub stdout: Option<ChildStdout>,
    pub stderr: Option<ChildStderr>,
}

impl GroupChild {
    pub fn id(&self) -> Option<u32> {
        self.child.id()
    }

    pub async fn wait(&mut self) -> io::Result<ExitStatus> {
        drop(self.stdin.take());
        let status = self.child.wait().await?;
        // A descendant can hold the pipes or the working directory long after the CLI exits.
        if let Some(job) = self.job.take() {
            job.finish_async().await;
        }
        Ok(status)
    }
}

pub fn spawn_group(command: &mut Command) -> io::Result<GroupChild> {
    let job = Job::new()?;
    let mut child = command.creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_SUSPENDED).kill_on_drop(true).spawn()?;
    let raw = child.raw_handle().ok_or_else(|| io::Error::other("missing child handle"))?;
    // SAFETY: The child hasn't been waited for and owns this handle until after assignment.
    job.assign(unsafe { BorrowedHandle::borrow_raw(raw) })?;
    resume(child.id().ok_or_else(|| io::Error::other("missing child PID"))?)?;
    Ok(GroupChild {
        job: Some(job),
        stdin: child.stdin.take(),
        stdout: child.stdout.take(),
        stderr: child.stderr.take(),
        child,
    })
}

/// Tokio exposes the process handle but not the thread handle. A child created suspended hasn't run
/// any code yet, so its initial thread is the one to resume.
fn resume(pid: u32) -> io::Result<()> {
    // SAFETY: No pointers. The call returns a fresh handle or INVALID_HANDLE_VALUE.
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if raw == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: The successful snapshot returned a new, valid handle.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(raw) };
    let size = u32::try_from(size_of::<THREADENTRY32>()).map_err(io::Error::other)?;
    let mut entry = THREADENTRY32 { dwSize: size, ..Default::default() };
    // SAFETY: The snapshot stays open and entry is a sized, writable thread entry.
    let mut more = unsafe { Thread32First(snapshot.as_raw_handle(), &raw mut entry) };
    while more != 0 {
        if entry.th32OwnerProcessID == pid {
            return resume_thread(pid, entry.th32ThreadID);
        }
        // SAFETY: The same snapshot and entry as for Thread32First.
        more = unsafe { Thread32Next(snapshot.as_raw_handle(), &raw mut entry) };
    }
    Err(io::Error::other("couldn't find the suspended child's thread"))
}

fn resume_thread(pid: u32, id: u32) -> io::Result<()> {
    // SAFETY: OpenThread takes no pointers and returns a new handle or null.
    let raw = unsafe { OpenThread(THREAD_SUSPEND_RESUME | THREAD_QUERY_LIMITED_INFORMATION, 0, id) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: The handle returned by OpenThread is valid and uniquely owned.
    let thread = unsafe { OwnedHandle::from_raw_handle(raw) };
    // The thread could have exited and its ID been reused since the snapshot.
    // SAFETY: The thread handle is open with THREAD_QUERY_LIMITED_INFORMATION.
    if unsafe { GetProcessIdOfThread(thread.as_raw_handle()) } != pid {
        return Err(io::Error::other("the suspended child exited before it could start"));
    }
    // SAFETY: The thread handle stays open and has THREAD_SUSPEND_RESUME access.
    if unsafe { ResumeThread(thread.as_raw_handle()) } == u32::MAX {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
