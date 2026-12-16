//! Which key the app uses: the one in the system's credential store, or the first time this build runs, the one an
//! earlier build kept, moved into the store, or else a new one. Nothing is moved or made until the store has said,
//! without an error, that it holds no key, so a store that's locked or not running never gives the device another
//! identity. Nothing is read from a file, so the desktop app's earlier `desktop.key` stays as it was, and the hub on
//! its computer admits a new key when the app dials it.

use std::path::{Path, PathBuf};

use client_endpoint::ClientKey;

use crate::store::{Store, StoreError};
use crate::system::STORE;

#[derive(Debug, thiserror::Error)]
pub enum KeyError {
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The bytes kept `at` aren't a key. Never replaced, since they may be the app's identity.
    #[error("the key kept {at} isn't one the app can use: {why}")]
    Unreadable { at: String, why: String },
    /// What the store gave back after the app kept a key there isn't that key.
    #[error("{STORE} gave back a different key from the one the app kept there")]
    NotKept,
    #[error("couldn't take {}, which the app holds while it keeps its key: {source}", path.display())]
    Lock {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

/// The app's key. Blocks while the store answers. `lock` is held while a key is moved or made, so two copies of the app
/// on one data directory agree on one.
pub(crate) fn read_or_make(store: &(impl Store + ?Sized), lock: &Path) -> Result<ClientKey, KeyError> {
    if let Some(kept) = store.read()? {
        return parsed(&kept, "in the store");
    }
    let _held = held(lock)?;
    // Another copy of the app may have kept one while this one waited.
    if let Some(kept) = store.read()? {
        return parsed(&kept, "in the store");
    }
    if let Some(earlier) = store.read_earlier()? {
        let key = parsed(&earlier, "by an earlier version")?;
        keep(store, &key)?;
        tracing::info!(name: "client_key.moved", "Moved this device's key to where this version keeps it");
        if let Err(e) = store.delete_earlier() {
            tracing::warn!(
                name: "client_key.left_behind",
                error = %e,
                "Couldn't delete where an earlier version kept this device's key, which still holds a copy"
            );
        }
        return Ok(key);
    }
    let key = ClientKey::make();
    keep(store, &key)?;
    tracing::info!(name: "client_key.made", "Made this device's key, since the store held none");
    Ok(key)
}

/// Keeps `key` in the store, and reads it back, so the app uses only a key the store gives.
fn keep(store: &(impl Store + ?Sized), key: &ClientKey) -> Result<(), KeyError> {
    store.write(key.to_text().as_bytes())?;
    let kept = store.read()?.ok_or(KeyError::NotKept)?;
    if parsed(&kept, "in the store")?.public() != key.public() {
        return Err(KeyError::NotKept);
    }
    Ok(())
}

fn parsed(bytes: &[u8], at: &str) -> Result<ClientKey, KeyError> {
    let unreadable = |why: String| KeyError::Unreadable { at: at.to_string(), why };
    let text = std::str::from_utf8(bytes).map_err(|e| unreadable(e.to_string()))?;
    ClientKey::from_text(text).map_err(|e| unreadable(e.to_string()))
}

/// Held until it drops. A copy of the app that stopped lets go of it, however it stopped.
fn held(path: &Path) -> Result<std::fs::File, KeyError> {
    let unheld = |source| KeyError::Lock { path: path.to_path_buf(), source };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(unheld)?;
    }
    let file = std::fs::File::options().create(true).truncate(false).write(true).open(path).map_err(unheld)?;
    file.lock().map_err(unheld)?;
    Ok(file)
}
