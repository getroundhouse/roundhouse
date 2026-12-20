use std::path::Path;

use protocol::client::providers::{LocalStorage, StorageOutcome};

use super::folders;
use crate::store::{Store, StoreError};

#[derive(Clone, Copy)]
pub(crate) enum LocalFiles {
    Disk,
    InMemory,
}

impl LocalFiles {
    pub(crate) fn read(self, store: &Store) -> Result<LocalStorage, StoreError> {
        let (mut storage, _) = store.local_storage()?;
        if matches!(self, Self::Disk) && storage.folder != storage.default_folder {
            storage.problem = folders::available(Path::new(&storage.folder)).err().map(|e| e.to_string());
        }
        Ok(storage)
    }

    pub(crate) fn check(
        self,
        store: &Store,
        folder: &str,
        expected: u64,
    ) -> Result<Option<StorageOutcome>, StoreError> {
        let (storage, workspaces) = store.local_storage()?;
        if storage.revision != expected {
            return Ok(Some(StorageOutcome::Changed(storage)));
        }
        let default = (folder == storage.default_folder).then_some(workspaces.as_path());
        if matches!(self, Self::Disk)
            && let Err(e) = folders::check(Path::new(folder), default)
        {
            return Ok(Some(StorageOutcome::Refused(e.to_string())));
        }
        Ok(None)
    }
}
