/// Kills and waits for a child of this process, so whatever else waits for it can't tell how it ended. On the only
/// thread of a test's runtime, nothing else can have waited for it first.
pub fn reap(pid: u32) {
    let child = i32::try_from(pid).unwrap_or_else(|_| panic!("{pid} isn't a pid"));
    assert!(child > 1, "expected a child pid, got {pid}");
    let mut status = 0;
    // SAFETY: Both take any PID, and `waitpid` writes only `status`, which outlives the call.
    let reaped = unsafe {
        libc::kill(child, libc::SIGKILL);
        libc::waitpid(child, &raw mut status, 0)
    };
    assert_eq!(reaped, child, "{pid} was waited for already: {}", std::io::Error::last_os_error());
}
