//! Clients admitted by key, listed in `hub_endpoint::client_list` on disk, or in a map in a hub that keeps everything
//! in memory.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use hub_endpoint::client_list::Listed;
use parking_lot::Mutex;
use protocol::client::ApiError;

use crate::error::internal;

enum Backing {
    Disk(PathBuf),
    Memory(ClientListInMemory),
}

/// What an in-memory hub keeps in place of its list of clients: each key, with the name it's listed under. A clone is
/// the same list, so a client on the hub's machine can list itself, as one lists itself in the file.
#[derive(Clone, Default)]
pub struct ClientListInMemory(Arc<Mutex<BTreeMap<String, String>>>);

impl ClientListInMemory {
    pub fn list(&self, key: &str, name: &str) {
        self.0.lock().insert(key.to_string(), name.to_string());
    }
}

pub(crate) struct AuthorizedClients {
    backing: Backing,
}

impl AuthorizedClients {
    pub(crate) fn on_disk(path: PathBuf) -> Self {
        Self { backing: Backing::Disk(path) }
    }

    pub(crate) fn in_memory(list: ClientListInMemory) -> Self {
        Self { backing: Backing::Memory(list) }
    }

    pub(crate) async fn read(&self) -> Result<Vec<Listed>, ApiError> {
        match &self.backing {
            Backing::Disk(path) => on_disk(path, hub_endpoint::client_list::read).await,
            Backing::Memory(list) => {
                Ok(list.0.lock().iter().map(|(key, name)| Listed { key: key.clone(), name: name.clone() }).collect())
            }
        }
    }

    pub(crate) async fn remove(&self, key: String) -> Result<bool, ApiError> {
        match &self.backing {
            Backing::Disk(path) => on_disk(path, move |list| hub_endpoint::client_list::remove(list, &key)).await,
            Backing::Memory(list) => Ok(list.0.lock().remove(&key).is_some()),
        }
    }

    pub(crate) async fn set_name(&self, key: String, name: String) -> Result<(), ApiError> {
        match &self.backing {
            Backing::Disk(path) => {
                on_disk(path, move |list| hub_endpoint::client_list::set_name(list, &key, &name)).await
            }
            Backing::Memory(list) => {
                list.list(&key, &name);
                Ok(())
            }
        }
    }

    pub(crate) async fn name_of(&self, key: String) -> Result<Option<String>, ApiError> {
        match &self.backing {
            Backing::Disk(path) => on_disk(path, move |list| hub_endpoint::client_list::name_of(list, &key)).await,
            Backing::Memory(list) => Ok(list.0.lock().get(&key).cloned()),
        }
    }
}

async fn on_disk<T: Send + 'static>(
    path: &Path,
    work: impl FnOnce(&Path) -> Result<T, hub_endpoint::EndpointError> + Send + 'static,
) -> Result<T, ApiError> {
    let list = path.to_path_buf();
    tokio::task::spawn_blocking(move || work(&list))
        .await
        .map_err(|e| internal(e.to_string()))?
        .map_err(|e| internal(e.to_string()))
}
