//! The most memory the process has held at once, as its system counts what's resident.

pub(crate) use system::bytes;

#[cfg(unix)]
mod system {
    use std::mem::MaybeUninit;

    use anyhow::ensure;

    /// macOS counts `ru_maxrss` in bytes, and Linux in kilobytes.
    const COUNTED_IN: u64 = if cfg!(target_os = "macos") { 1 } else { 1024 };

    pub(crate) fn bytes() -> anyhow::Result<u64> {
        let mut usage = MaybeUninit::<libc::rusage>::uninit();
        // SAFETY: `getrusage` writes a whole `rusage` to the pointer, which is to one, and `RUSAGE_SELF` is this
        // process.
        let failed = unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) } != 0;
        ensure!(
            !failed,
            "the system didn't say how much memory this process used: {}",
            std::io::Error::last_os_error()
        );
        // SAFETY: `getrusage` succeeded, so it wrote the whole of it.
        let usage = unsafe { usage.assume_init() };
        Ok(u64::try_from(usage.ru_maxrss)? * COUNTED_IN)
    }
}

#[cfg(windows)]
mod system {
    use anyhow::ensure;
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    pub(crate) fn bytes() -> anyhow::Result<u64> {
        let size = u32::try_from(size_of::<PROCESS_MEMORY_COUNTERS>())?;
        let mut counters = PROCESS_MEMORY_COUNTERS { cb: size, ..PROCESS_MEMORY_COUNTERS::default() };
        // SAFETY: `counters` is a `PROCESS_MEMORY_COUNTERS` of `size` bytes, which Windows writes no more than, and
        // `GetCurrentProcess` gives a handle to this process that needn't be closed.
        let succeeded = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &raw mut counters, size) } != 0;
        ensure!(succeeded, "Windows didn't say how much memory this process used: {}", std::io::Error::last_os_error());
        Ok(u64::try_from(counters.PeakWorkingSetSize)?)
    }
}
