use std::fs::File;
use std::path::Path;

/// nextest starts a process for each test, so a `OnceLock` alone would run `work` for every test. Under `cargo test`,
/// the caller's `OnceLock` runs once per process.
pub fn once_per_run(dir: &Path, name: &str, work: impl FnOnce()) {
    let failed = |doing: &str, e: std::io::Error| -> ! { panic!("couldn't {doing} in {}: {e}", dir.display()) };
    std::fs::create_dir_all(dir).unwrap_or_else(|e| failed("make it", e));
    let Ok(run) = std::env::var("NEXTEST_RUN_ID") else { return work() };
    let lock = File::create(dir.join(format!("{name}.lock"))).unwrap_or_else(|e| failed("make the lock", e));
    lock.lock().unwrap_or_else(|e| failed("take the lock", e));
    let last_run = dir.join(format!("{name}.run"));
    if std::fs::read_to_string(&last_run).is_ok_and(|last| last == run) {
        return;
    }
    work();
    std::fs::write(last_run, run).unwrap_or_else(|e| failed("say which run built it", e));
}
