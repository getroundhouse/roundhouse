use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::dialed::hub_runs;

const ASK_EVERY: Duration = Duration::from_millis(500);
const LOOK_EVERY: Duration = Duration::from_millis(25);

/// Asks again until a hub has its lock. The hub before lets go of it a moment before its launcher exits, and launchd
/// does nothing for a job that's still running.
#[expect(clippy::disallowed_methods, reason = "the pace of looking again while launchd starts the hub")]
pub(super) fn once_started(
    lock: &Path,
    for_up_to: Duration,
    mut ask: impl FnMut() -> io::Result<()>,
) -> io::Result<()> {
    let deadline = Instant::now() + for_up_to;
    loop {
        ask()?;
        let again = Instant::now() + ASK_EVERY;
        while Instant::now() < again {
            if hub_runs(lock) {
                return Ok(());
            }
            std::thread::sleep(LOOK_EVERY);
        }
        if Instant::now() >= deadline {
            let waited = format!("its launcher started no hub in {} seconds", for_up_to.as_secs());
            return Err(io::Error::new(io::ErrorKind::TimedOut, waited));
        }
    }
}
