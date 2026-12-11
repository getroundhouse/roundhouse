use std::fs::{File, TryLockError};
use std::sync::atomic::{AtomicU16, Ordering};

use process::testing::WholeEnvironment;

pub(super) fn off_the_internet(environment: &mut WholeEnvironment) {
    environment
        .set(protocol::testing::ENV_TEST_NO_RELAYS, "1")
        .set(protocol::testing::ENV_TEST_ENDPOINT_PORTS, endpoint_ports().to_string());
}

/// Ports no other test daemon is given, of this run or another at once, since a hub of another test could take the one
/// a hub kept while it restarts, and an adapter's worker, with no relay or address file, would never find that hub
/// again. Each block is held by a lock on a file, which the system lets go of however the run ends.
fn endpoint_ports() -> u16 {
    const PORTS: std::ops::Range<u16> = 10_000..20_000;
    static CLAIMED: AtomicU16 = AtomicU16::new(0);
    let per_daemon = hub::EndpointPorts::FOR_A_TEST;
    let blocks = (PORTS.end - PORTS.start) / per_daemon;
    let dir = std::env::temp_dir().join("roundhouse-test-ports");
    std::fs::create_dir_all(&dir).unwrap();
    // From a place set by the process ID, so runs at once mostly try different blocks first.
    let from = u16::try_from(std::process::id() % u32::from(blocks)).unwrap();
    for tried in 0..blocks {
        let first = PORTS.start + (from + tried + CLAIMED.load(Ordering::Relaxed)) % blocks * per_daemon;
        let lock = File::create(dir.join(format!("{first}.lock"))).unwrap();
        match lock.try_lock() {
            Ok(()) => {
                CLAIMED.fetch_add(1, Ordering::Relaxed);
                // Open, and so locked, until the run ends.
                std::mem::forget(lock);
                return first;
            }
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(e)) => panic!("claiming ports {first}: {e}"),
        }
    }
    panic!("every block of ports for a test's hubs is claimed")
}
