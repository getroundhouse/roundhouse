/// When each client that paired did, and was last seen, by key. The list in `authorized-clients` says which clients
/// the hub admits; this is what the list doesn't keep: that a key paired, so the hub reaches its relay as it starts,
/// and the two times.
pub(super) const PAIRED_DEVICES: &str = r"
    CREATE TABLE paired_devices (
        key TEXT PRIMARY KEY,
        paired_at_ms INTEGER NOT NULL,
        last_seen_ms INTEGER NOT NULL
    );
";

/// The devices that paired with a token, which a hub that takes none has no use for: they pair again, by key.
pub(super) const TOKEN_DEVICES_DROPPED: &str = "DROP TABLE devices;";
