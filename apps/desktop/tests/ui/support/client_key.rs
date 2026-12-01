//! Where the clients of a test process keep their key.

#![cfg(test)]

/// Has every client of this test process keep its key in a directory of its own, not the user's, once.
pub(super) fn keep_this_processs_client_key_apart() {
    static KEYS: std::sync::Once = std::sync::Once::new();
    KEYS.call_once(|| {
        // Left, as the process ends with its tests, in the temporary directory they all use.
        let dir = Box::leak(Box::new(process::testing::tmp_dir("keys-")));
        local_hub::use_client_keys(local_hub::ClientKeys::in_file_at(dir.path().join("cli.key")));
    });
}
