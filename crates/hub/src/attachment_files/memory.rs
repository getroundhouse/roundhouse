use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::{Mutex, MutexGuard};
use protocol::model::AttachmentId;

use super::FileFor;

/// Each attachment's bytes, by what it's kept for and its ID.
type Files = HashMap<(FileFor, AttachmentId), Vec<u8>>;

/// The bytes of an in-memory hub's attachments. Whoever starts the hub makes it and keeps a clone, to read what the hub
/// holds as it runs.
#[derive(Clone, Default)]
pub struct AttachmentsInMemory(Arc<Mutex<Files>>);

impl AttachmentsInMemory {
    pub fn count_for(&self, kept_for: &FileFor) -> usize {
        self.lock().keys().filter(|(owner, _)| owner == kept_for).count()
    }

    /// Lets go of the bytes kept for `kept_for`, as losing them from a disk would, and leaves the records that name
    /// them.
    pub fn clear_for(&self, kept_for: &FileFor) {
        self.lock().retain(|(owner, _), _| owner != kept_for);
    }

    pub(super) fn lock(&self) -> MutexGuard<'_, Files> {
        self.0.lock()
    }
}
