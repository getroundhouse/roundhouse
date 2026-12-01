//! The migration for the clients that paired, which has its place in `MIGRATIONS`.

/// When each client that paired did, and when it was last seen, by its key. Which clients the hub admits, and the names
/// they're listed under, are the list's, in `authorized-clients`, which pairing adds to and revoking takes from. This
/// is what the list doesn't keep: that a key paired, so the hub reaches its relay as it starts, and the two times.
pub(super) const PAIRED_DEVICES: &str = r"
    CREATE TABLE paired_devices (
        key TEXT PRIMARY KEY,
        paired_at_ms INTEGER NOT NULL,
        last_seen_ms INTEGER NOT NULL
    );
";
