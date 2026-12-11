use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::{Mutex, MutexGuard};

use super::LoginFile;

/// The secrets an in-memory hub holds for one kind of login. Whoever starts the hub makes it and keeps a clone, to read
/// what the hub holds as it runs.
#[derive(Clone, Default)]
pub struct SecretsInMemory(Arc<Mutex<HashMap<LoginFile, Vec<u8>>>>);

impl SecretsInMemory {
    /// How many of the secrets hold `needle`, or how many there are for an empty one.
    pub fn holding(&self, needle: &str) -> usize {
        let needle = needle.as_bytes();
        let secrets = self.lock();
        if needle.is_empty() {
            return secrets.len();
        }
        secrets.values().filter(|bytes| bytes.windows(needle.len()).any(|w| w == needle)).count()
    }

    pub(super) fn lock(&self) -> MutexGuard<'_, HashMap<LoginFile, Vec<u8>>> {
        self.0.lock()
    }
}
