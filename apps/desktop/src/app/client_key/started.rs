use device_key::{DeviceKey, Store, StoreError};
use local_hub::ClientKeys;
use protocol::paths::Paths;

use super::gpuis;
use crate::app::saved_hubs::client_key_credential;

/// What the hub's list calls the app.
const NAME: &str = "desktop";

/// The account, or user, the key is kept under in the store, which GPUI kept it under too.
pub(super) const ACCOUNT: &str = "client key";

/// Held by the app while it moves or makes its key, beside the hub's files.
const LOCK: &str = "client-key.lock";

/// Has every client of this process dial with the app's key from now on, asking the store for it on the first dial.
pub(crate) fn start(paths: &Paths) {
    let name = client_key_credential(&paths.data_dir);
    let open = move || -> Result<Box<dyn Store>, StoreError> {
        Ok(Box::new(WithGpuis { now: device_key::open_the_system_store(&name, ACCOUNT)?, name: name.clone() }))
    };
    let key = DeviceKey::new(open, paths.data_dir.join(LOCK));
    local_hub::use_client_keys(ClientKeys::kept(NAME, move || key.key().map_err(|e| e.to_string())));
}

/// The store, and where builds before this one kept the key through GPUI, which the key moves from the first time.
struct WithGpuis {
    now: Box<dyn Store>,
    /// What both keep the key under, which tells this data directory's apart.
    name: String,
}

impl Store for WithGpuis {
    fn read(&self) -> Result<Option<Vec<u8>>, StoreError> {
        self.now.read()
    }

    fn write(&self, key: &[u8]) -> Result<(), StoreError> {
        self.now.write(key)
    }

    fn read_earlier(&self) -> Result<Option<Vec<u8>>, StoreError> {
        gpuis::read(&self.name)
    }

    fn delete_earlier(&self) -> Result<(), StoreError> {
        gpuis::delete(&self.name)
    }
}
