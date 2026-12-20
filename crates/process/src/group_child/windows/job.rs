use std::io;
use std::os::windows::io::{AsRawHandle as _, BorrowedHandle, FromRawHandle as _, OwnedHandle};
use std::os::windows::process::{CommandExt as _, ProcThreadAttributeList};
use std::process::{Child, Command};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::ERROR_MORE_DATA;
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_BASIC_PROCESS_ID_LIST,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicProcessIdList, JobObjectExtendedLimitInformation,
    QueryInformationJobObject, SetInformationJobObject,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROC_THREAD_ATTRIBUTE_JOB_LIST, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};

/// The only handle to an unnamed job. Windows closes it even if the worker is killed.
#[must_use]
pub struct Job(OwnedHandle);

impl Job {
    pub fn new() -> io::Result<Self> {
        // SAFETY: Null security attributes make the handle non-inheritable. Null name creates a fresh job.
        let raw = unsafe { CreateJobObjectW(null(), null()) };
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: CreateJobObjectW returned a new, valid handle.
        let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let size = u32::try_from(size_of_val(&limits)).map_err(io::Error::other)?;
        // SAFETY: The class and size match limits, which lives for the call. The job is still open.
        let set = unsafe {
            SetInformationJobObject(raw, JobObjectExtendedLimitInformation, (&raw const limits).cast(), size)
        };
        if set == 0 { Err(io::Error::last_os_error()) } else { Ok(Self(handle)) }
    }

    /// Windows assigns the job before the child can start any descendants.
    pub(super) fn spawn(&self, command: &mut Command) -> io::Result<Child> {
        let jobs = [self.0.as_raw_handle()];
        let attributes =
            ProcThreadAttributeList::build().attribute(PROC_THREAD_ATTRIBUTE_JOB_LIST as usize, &jobs).finish()?;
        command.spawn_with_attributes(&attributes)
    }

    /// For a shell that portable-pty has already started.
    pub fn assign(&self, child: BorrowedHandle<'_>) -> io::Result<()> {
        // SAFETY: Both handles stay open for this call. Windows checks their types and access rights.
        let assigned = unsafe { AssignProcessToJobObject(self.0.as_raw_handle(), child.as_raw_handle()) };
        if assigned == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }

    /// The job kills all members, including any started since the query. Hold the processes we saw
    /// open so we can wait for Windows to actually release their files before a worktree is moved.
    fn end(self) -> Vec<OwnedHandle> {
        let handles = self.members().into_iter().filter_map(wait_handle).collect();
        drop(self);
        handles
    }

    pub(super) async fn finish_async(self) {
        let handles = self.end();
        if !handles.is_empty() {
            let _ = tokio::task::spawn_blocking(move || wait_for_exit(handles)).await;
        }
    }

    /// Called by the thread that waited for the terminal shell.
    pub fn finish(self) {
        wait_for_exit(self.end());
    }

    fn members(&self) -> Vec<usize> {
        // JOBOBJECT_BASIC_PROCESS_ID_LIST has two DWORD counts followed by pointer-sized PIDs.
        // Unused slots stay zero. A failed query only loses the wait, never the kill on close.
        const HEADER: usize = std::mem::offset_of!(JOBOBJECT_BASIC_PROCESS_ID_LIST, ProcessIdList) / size_of::<usize>();
        let mut list = vec![0usize; HEADER + 8];
        loop {
            let Ok(size) = u32::try_from(size_of_val(list.as_slice())) else { return Vec::new() };
            // SAFETY: The job is open. The buffer is pointer-aligned and has room for the header
            // and at least one PID. The call writes at most size bytes and the result length is optional.
            let read = unsafe {
                QueryInformationJobObject(
                    self.0.as_raw_handle(),
                    JobObjectBasicProcessIdList,
                    list.as_mut_ptr().cast(),
                    size,
                    null_mut(),
                )
            };
            if read != 0 {
                return list.into_iter().skip(HEADER).take_while(|id| *id != 0).collect();
            }
            if io::Error::last_os_error().raw_os_error() != Some(ERROR_MORE_DATA.cast_signed()) {
                return Vec::new();
            }
            list = vec![0; list.len() * 2];
        }
    }
}

fn wait_handle(pid: usize) -> Option<OwnedHandle> {
    let pid = u32::try_from(pid).ok()?;
    // SAFETY: OpenProcess returns null or a new handle. It only grants the right to wait.
    let raw = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    // SAFETY: Only the non-null handle returned above is taken into ownership.
    (!raw.is_null()).then(|| unsafe { OwnedHandle::from_raw_handle(raw) })
}

fn wait_for_exit(handles: Vec<OwnedHandle>) {
    let limit = Duration::from_millis(u64::from(crate::windows::ENDING_WAIT_MS));
    let start = Instant::now();
    for handle in handles {
        let left = limit.saturating_sub(start.elapsed());
        if left.is_zero() {
            break;
        }
        // SAFETY: The handle stays open for the wait and has PROCESS_SYNCHRONIZE access.
        unsafe { WaitForSingleObject(handle.as_raw_handle(), u32::try_from(left.as_millis()).unwrap_or_default()) };
    }
}
