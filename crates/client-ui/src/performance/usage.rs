//! Usage of this app process. The hub and agents may be on another machine.

use std::time::{Duration, Instant};

#[derive(Clone, Copy, Default)]
pub(crate) struct Usage {
    pub(crate) cpu_percent: Option<f64>,
    pub(crate) memory_bytes: Option<u64>,
}

#[derive(Default)]
pub(super) struct Sampler {
    previous: Option<(Instant, Duration)>,
}

impl Sampler {
    pub(super) fn sample(&mut self) -> Usage {
        let cpu = cpu_time();
        let cpu_percent = self.percent(Instant::now(), cpu);
        Usage { cpu_percent, memory_bytes: memory_bytes() }
    }

    /// One fully occupied core counts as 100%. Use the actual time between reads, even after sleep.
    fn percent(&mut self, now: Instant, cpu: Option<Duration>) -> Option<f64> {
        let (then, before) = std::mem::replace(&mut self.previous, cpu.map(|time| (now, time)))?;
        let elapsed = now.saturating_duration_since(then);
        let used = cpu?.checked_sub(before)?;
        (!elapsed.is_zero()).then(|| 100.0 * used.div_duration_f64(elapsed))
    }
}

#[cfg(unix)]
fn cpu_time() -> Option<Duration> {
    let mut time = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: The clock writes one timespec to the supplied storage.
    if unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &raw mut time) } != 0 {
        return None;
    }
    Some(Duration::new(time.tv_sec.try_into().ok()?, time.tv_nsec.try_into().ok()?))
}

#[cfg(target_os = "macos")]
fn memory_bytes() -> Option<u64> {
    let pid = libc::pid_t::try_from(std::process::id()).ok()?;
    let mut info = std::mem::MaybeUninit::<libc::rusage_info_v0>::uninit();
    // SAFETY: RUSAGE_INFO_V0 selects the exact structure allocated here. Success initializes it.
    unsafe {
        if libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V0, info.as_mut_ptr().cast()) != 0 {
            return None;
        }
        Some(info.assume_init().ri_phys_footprint)
    }
}

#[cfg(target_os = "ios")]
fn memory_bytes() -> Option<u64> {
    use mach2::kern_return::KERN_SUCCESS;
    use mach2::task::task_info;
    use mach2::task_info::{TASK_VM_INFO, task_vm_info};
    use mach2::traps::mach_task_self;
    use mach2::vm_types::natural_t;

    let mut info = task_vm_info::default();
    let mut count = u32::try_from(size_of::<task_vm_info>() / size_of::<natural_t>()).ok()?;
    // SAFETY: The current task port is valid and count limits the write to the words in info.
    let result = unsafe { task_info(mach_task_self(), TASK_VM_INFO, (&raw mut info).cast(), &raw mut count) };
    let written = usize::try_from(count).ok()? * size_of::<natural_t>();
    let needed = std::mem::offset_of!(task_vm_info, phys_footprint) + size_of::<u64>();
    (result == KERN_SUCCESS && written >= needed).then_some(info.phys_footprint)
}

#[cfg(target_os = "linux")]
fn memory_bytes() -> Option<u64> {
    resident_bytes(&std::fs::read_to_string("/proc/self/status").ok()?)
}

#[cfg(any(target_os = "linux", test))]
fn resident_bytes(status: &str) -> Option<u64> {
    let rss = status.lines().find_map(|line| line.strip_prefix("VmRSS:"))?;
    rss.trim().strip_suffix("kB")?.trim().parse::<u64>().ok()?.checked_mul(1024)
}

#[cfg(windows)]
fn cpu_time() -> Option<Duration> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

    let mut times = [FILETIME::default(); 4];
    let [created, exited, kernel, user] = &mut times;
    // SAFETY: The current process handle is valid and the four output pointers refer to distinct FILETIMEs.
    if unsafe { GetProcessTimes(GetCurrentProcess(), created, exited, kernel, user) } == 0 {
        return None;
    }
    let ticks = |time: &FILETIME| u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime);
    Some(Duration::from_nanos((ticks(kernel) + ticks(user)) * 100))
}

#[cfg(windows)]
fn memory_bytes() -> Option<u64> {
    use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    let mut counters = PROCESS_MEMORY_COUNTERS::default();
    let size = u32::try_from(size_of::<PROCESS_MEMORY_COUNTERS>()).ok()?;
    // SAFETY: The current process handle is valid and counters has room for the requested number of bytes.
    if unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &raw mut counters, size) } == 0 {
        return None;
    }
    u64::try_from(counters.WorkingSetSize).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_needs_two_readings_and_counts_all_cores_over_the_elapsed_time() {
        let mut sampler = Sampler::default();
        let start = Instant::now();
        let mut sample = |second, cpu: Option<u64>| {
            sampler.percent(start + Duration::from_secs(second), cpu.map(Duration::from_secs))
        };
        assert_eq!(sample(0, Some(2)), None);
        assert_eq!(sample(2, Some(5)), Some(150.0));
        assert_eq!(sample(3, None), None);
        assert_eq!(sample(4, Some(7)), None);
        assert_eq!(sample(6, Some(8)), Some(50.0));
    }

    #[test]
    fn linux_reports_resident_memory_in_kibibytes() {
        assert_eq!(resident_bytes("VmSize: 2048 kB\nVmRSS:\t1024 kB\n"), Some(1_048_576));
        assert_eq!(resident_bytes("VmSize: 2048 kB\n"), None);
    }
}
