//! Process measurements for the hub, workers and their agents. See "Reading the evidence"
//! in docs/principles/observability.md.

use std::time::Duration;

use crate::ProcessRecord;

/// Cumulative time spent on all cores by this process, excluding its children.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CpuTime {
    pub user: Duration,
    pub system: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Usage {
    pub cpu: Option<CpuTime>,
    pub resident_bytes: Option<u64>,
}

impl ProcessRecord {
    /// The start time must match in the same OS snapshot or through the same process
    /// handle as the counters. A PID by itself can refer to a later run.
    pub fn usage(&self) -> Option<Usage> {
        measure(self)
    }
}

#[cfg(target_os = "linux")]
fn measure(record: &ProcessRecord) -> Option<Usage> {
    let stat = std::fs::read_to_string(format!("/proc/{}/stat", record.pid)).ok()?;
    // SAFETY: sysconf takes a system constant and writes no memory.
    let hz = u32::try_from(unsafe { libc::sysconf(libc::_SC_CLK_TCK) }).ok();
    // SAFETY: the page size has the same calling convention.
    let page = u64::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).ok();
    from_stat(&stat, &record.started, hz, page)
}

#[cfg(target_os = "linux")]
fn from_stat(stat: &str, started: &str, hz: Option<u32>, page: Option<u64>) -> Option<Usage> {
    if crate::unix::start_from_stat(stat)? != started {
        return None;
    }
    // Field 3 is the state. The executable name in field 2 can include spaces and parentheses.
    let (_, tail) = stat.rsplit_once(')')?;
    let mut fields = tail.split_ascii_whitespace();
    if matches!(fields.next()?, "Z" | "X") {
        return None;
    }
    let field = |n: usize| fields.clone().nth(n - 4)?.parse::<u64>().ok();
    let time = |n| Duration::from_secs(field(n)?).checked_div(hz?);
    let cpu = time(14).zip(time(15)).map(|(user, system)| CpuTime { user, system });
    let resident_bytes = field(24).zip(page).and_then(|(pages, size)| pages.checked_mul(size));
    Some(Usage { cpu, resident_bytes })
}

#[cfg(target_os = "macos")]
fn measure(record: &ProcessRecord) -> Option<Usage> {
    let pid = libc::c_int::try_from(record.pid).ok()?;
    let size = libc::c_int::try_from(size_of::<libc::proc_taskallinfo>()).ok()?;
    let mut info = std::mem::MaybeUninit::<libc::proc_taskallinfo>::uninit();
    // SAFETY: the buffer is aligned and large enough for the requested flavor.
    let written = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTASKALLINFO, 0, info.as_mut_ptr().cast(), size) };
    if written != size {
        return None;
    }
    // SAFETY: proc_pidinfo filled the entire structure.
    let info = unsafe { info.assume_init() };
    if crate::unix::start_from_bsd(&info.pbsd) != record.started {
        return None;
    }
    Some(Usage { cpu: mach_cpu(&info.ptinfo), resident_bytes: Some(info.ptinfo.pti_resident_size) })
}

#[cfg(target_os = "macos")]
#[expect(deprecated, reason = "libc still exposes this Darwin call, so converting ticks needs no other binding")]
fn mach_cpu(task: &libc::proc_taskinfo) -> Option<CpuTime> {
    let mut scale = libc::mach_timebase_info { numer: 0, denom: 0 };
    // SAFETY: scale lives until the kernel has filled in both integers.
    if unsafe { libc::mach_timebase_info(&raw mut scale) } != 0 {
        return None;
    }
    let time = |ticks: u64| {
        let nanos = (u128::from(ticks) * u128::from(scale.numer)).checked_div(u128::from(scale.denom))?;
        Some(Duration::from_nanos(u64::try_from(nanos).ok()?))
    };
    Some(CpuTime { user: time(task.pti_total_user)?, system: time(task.pti_total_system)? })
}

#[cfg(windows)]
use crate::windows::measure;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reused_pid_never_reports_the_new_process() {
        let record = ProcessRecord { pid: std::process::id(), started: "other".into() };
        assert_eq!(record.usage(), None);
    }

    #[test]
    fn a_running_process_reports_resident_memory_and_both_cpu_modes() {
        let pid = std::process::id();
        let record = ProcessRecord { pid, started: crate::start_time(pid).unwrap() };
        let reading = record.usage().unwrap();
        assert!(reading.resident_bytes.is_some_and(|bytes| bytes > 0));
        let first = reading.cpu.unwrap();
        let next = record.usage().unwrap().cpu.unwrap();
        assert!(next.user >= first.user);
        assert!(next.system >= first.system);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_process_excludes_child_cpu_and_keeps_readable_counters_when_others_are_missing() {
        let stat = "4242 (a ) (b 7) S 1 4242 4242 0 -1 4194560 120 0 0 0 3 5 77 99 20 0 1 0 987654 2490368 166";
        let started = crate::unix::start_from_stat(stat).unwrap();
        let read = |stat: &str, hz| from_stat(stat, &started, hz, Some(4096));
        let cpu = CpuTime { user: Duration::from_millis(30), system: Duration::from_millis(50) };
        assert_eq!(read(stat, Some(100)), Some(Usage { cpu: Some(cpu), resident_bytes: Some(166 * 4096) }));
        assert_eq!(read(stat, None).unwrap().cpu, None);
        assert_eq!(read(stat, None).unwrap().resident_bytes, Some(166 * 4096));
        assert_eq!(read(&stat.replace(" 166", " -1"), Some(100)), Some(Usage { cpu: Some(cpu), resident_bytes: None }));
        assert_eq!(read(&stat.replace(" S ", " Z "), Some(100)), None);
        assert_eq!(read(&stat.replace("987654", "987655"), Some(100)), None);
    }
}
