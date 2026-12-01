#![cfg(test)]

/// Keeps this process's client key in a file of its own, not the user's.
pub(super) fn keep_this_processs_client_key_apart() {
    static KEYS: std::sync::Once = std::sync::Once::new();
    KEYS.call_once(|| {
        // Left, as the process ends with its tests, in the temporary directory they all use.
        let dir = Box::leak(Box::new(process::testing::tmp_dir("keys-")));
        local_hub::use_client_keys(local_hub::ClientKeys::in_file_at(dir.path().join("cli.key")));
    });
}
