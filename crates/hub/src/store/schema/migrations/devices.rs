/// When each client that paired did, and was last seen, by key. Which clients the hub admits is the list's, in
/// `authorized-clients`; this is what the list doesn't keep: that a key paired, so the hub reaches its relay as it starts,
/// and the two times.
pub(super) const PAIRED_DEVICES: &str = r"
    CREATE TABLE paired_devices (
        key TEXT PRIMARY KEY,
        paired_at_ms INTEGER NOT NULL,
        last_seen_ms INTEGER NOT NULL
    );
";
