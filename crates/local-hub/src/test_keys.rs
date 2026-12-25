use std::sync::Once;

use crate::{ClientKeys, use_client_keys};

/// Call before the first local or paired dial. Both choose the client key for the whole process.
pub fn use_test_keys() {
    static KEYS: Once = Once::new();
    KEYS.call_once(|| {
        // A later test process removes the directory once this one has exited.
        let dir = process::testing::tmp_dir("keys-").keep();
        let installed = use_client_keys(ClientKeys::in_file_at(dir.join("cli.key")));
        assert!(installed, "the process chose a client key before test setup");
    });
}
