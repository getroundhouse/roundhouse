use std::process::Command;

/// One that has exited and that nothing has waited for yet isn't, though it still has its PID. Panics if `ps` can't
/// run, since a test waiting for a process to go would take `false` for its going.
pub fn is_running(pid: u32) -> bool {
    if cfg!(windows) {
        return crate::start_time(pid).is_some();
    }
    let state = Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .unwrap_or_else(|e| panic!("couldn't run ps to see whether {pid} is running: {e}"));
    let state = String::from_utf8_lossy(&state.stdout);
    !state.trim().is_empty() && !state.trim().starts_with('Z')
}
