//! Clients admitted by key, backed by `dialing::client_list` on disk or an in-memory map in tests.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use dialing::client_list::Listed;
use parking_lot::Mutex;
use protocol::client::ApiError;

use crate::error::internal;

enum Backing {
    Disk(PathBuf),
    #[cfg_attr(not(any(test, feature = "testing")), expect(dead_code, reason = "constructed only in tests"))]
    Memory(Mutex<BTreeMap<String, String>>),
}

pub(crate) struct AuthorizedClients {
    backing: Backing,
}

impl AuthorizedClients {
    pub(crate) fn on_disk(path: PathBuf) -> Self {
        Self { backing: Backing::Disk(path) }
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn in_memory() -> Self {
        Self { backing: Backing::Memory(Mutex::new(BTreeMap::new())) }
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn seed(&self, key: String, name: String) -> Result<(), ApiError> {
        match &self.backing {
            Backing::Memory(entries) => {
                entries.lock().insert(key, name);
                Ok(())
            }
            Backing::Disk(_) => Err(internal("seed is only supported on an in-memory authorized client list")),
        }
    }

    pub(crate) async fn read(&self) -> Result<Vec<Listed>, ApiError> {
        match &self.backing {
            Backing::Disk(path) => on_disk(path, dialing::client_list::read).await,
            Backing::Memory(entries) => {
                Ok(entries.lock().iter().map(|(key, name)| Listed { key: key.clone(), name: name.clone() }).collect())
            }
        }
    }

    pub(crate) async fn remove(&self, key: String) -> Result<bool, ApiError> {
        match &self.backing {
            Backing::Disk(path) => on_disk(path, move |list| dialing::client_list::remove(list, &key)).await,
            Backing::Memory(entries) => Ok(entries.lock().remove(&key).is_some()),
        }
    }

    pub(crate) async fn set_name(&self, key: String, name: String) -> Result<(), ApiError> {
        match &self.backing {
            Backing::Disk(path) => on_disk(path, move |list| dialing::client_list::set_name(list, &key, &name)).await,
            Backing::Memory(entries) => {
                entries.lock().insert(key, name);
                Ok(())
            }
        }
    }

    pub(crate) async fn name_of(&self, key: String) -> Result<Option<String>, ApiError> {
        match &self.backing {
            Backing::Disk(path) => on_disk(path, move |list| dialing::client_list::name_of(list, &key)).await,
            Backing::Memory(entries) => Ok(entries.lock().get(&key).cloned()),
        }
    }
}

async fn on_disk<T: Send + 'static>(
    path: &Path,
    work: impl FnOnce(&Path) -> Result<T, dialing::DialError> + Send + 'static,
) -> Result<T, ApiError> {
    let list = path.to_path_buf();
    tokio::task::spawn_blocking(move || work(&list))
        .await
        .map_err(|e| internal(e.to_string()))?
        .map_err(|e| internal(e.to_string()))
}
