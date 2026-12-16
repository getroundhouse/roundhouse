use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use client_endpoint::ClientKey;
use parking_lot::Mutex;
use protocol::paths::{ENV_CLIENT_KEYS, ENV_HOME, ENV_WORKSPACES};

use crate::kept::read_or_make;
use crate::{DeviceKey, KeyError, Store, StoreError};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Asked {
    Read,
    Write,
    ReadEarlier,
    DeleteEarlier,
}

/// A credential store in memory, which fails each ask `fails` names once.
#[derive(Default)]
struct Fake {
    kept: Mutex<Option<Vec<u8>>>,
    earlier: Mutex<Option<Vec<u8>>>,
    fails: Mutex<HashMap<Asked, StoreError>>,
    /// What a read gives once the app has written, in place of what it wrote, as a store that changes it would.
    gives_back: Mutex<Option<Vec<u8>>>,
    asked: Mutex<Vec<Asked>>,
}

impl Fake {
    fn holding(kept: Option<&ClientKey>, earlier: Option<&ClientKey>) -> Self {
        let text = |key: Option<&ClientKey>| key.map(|key| key.to_text().into_bytes());
        Self { kept: Mutex::new(text(kept)), earlier: Mutex::new(text(earlier)), ..Self::default() }
    }

    fn failing(self, asked: Asked, error: StoreError) -> Self {
        self.fails.lock().insert(asked, error);
        self
    }

    fn ask(&self, asked: Asked) -> Result<(), StoreError> {
        self.asked.lock().push(asked);
        self.fails.lock().remove(&asked).map_or(Ok(()), Err)
    }

    fn asked(&self) -> Vec<Asked> {
        self.asked.lock().clone()
    }

    fn kept(&self) -> Option<String> {
        self.kept.lock().clone().map(|kept| String::from_utf8(kept).unwrap())
    }
}

impl Store for Fake {
    fn read(&self) -> Result<Option<Vec<u8>>, StoreError> {
        self.ask(Asked::Read)?;
        Ok(self.kept.lock().clone())
    }

    fn write(&self, key: &[u8]) -> Result<(), StoreError> {
        self.ask(Asked::Write)?;
        *self.kept.lock() = Some(self.gives_back.lock().clone().unwrap_or_else(|| key.to_vec()));
        Ok(())
    }

    fn read_earlier(&self) -> Result<Option<Vec<u8>>, StoreError> {
        self.ask(Asked::ReadEarlier)?;
        Ok(self.earlier.lock().clone())
    }

    fn delete_earlier(&self) -> Result<(), StoreError> {
        self.ask(Asked::DeleteEarlier)?;
        *self.earlier.lock() = None;
        Ok(())
    }
}

/// A separate data directory for each test, for the lock the app holds while it moves or makes its key.
struct DataDir(tempfile::TempDir);

impl DataDir {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    fn lock(&self) -> PathBuf {
        self.0.path().join("client-key.lock")
    }
}

fn failed() -> StoreError {
    StoreError::Failed { why: "org.freedesktop.DBus.Error.ServiceUnknown".to_string() }
}

fn refused() -> StoreError {
    StoreError::Refused { why: "the person cancelled".to_string() }
}

#[test]
fn a_key_the_store_holds_is_used_and_nothing_else_is_asked() {
    let (key, older) = (ClientKey::make(), ClientKey::make());
    let store = Fake::holding(Some(&key), Some(&older));

    let used = read_or_make(&store, &DataDir::new().lock()).unwrap();

    assert_eq!(used.public(), key.public());
    assert_eq!(store.asked(), [Asked::Read]);
}

#[test]
fn a_key_an_earlier_version_kept_moves_into_the_store_and_its_entry_goes() {
    let key = ClientKey::make();
    let store = Fake::holding(None, Some(&key));
    let data = DataDir::new();

    let used = read_or_make(&store, &data.lock()).unwrap();

    assert_eq!(used.public(), key.public());
    assert_eq!(store.kept(), Some(key.to_text()));
    assert!(store.earlier.lock().is_none());
    let moved = [Asked::Read, Asked::Read, Asked::ReadEarlier, Asked::Write, Asked::Read, Asked::DeleteEarlier];
    assert_eq!(store.asked(), moved);
}

/// Its entry goes only once the store has given back the key it was moved to.
#[test]
fn a_key_an_earlier_version_kept_stays_where_it_was_unless_the_store_gives_it_back() {
    let key = ClientKey::make();
    let unkept = Fake::holding(None, Some(&key)).failing(Asked::Write, refused());
    let changed = Fake::holding(None, Some(&key));
    *changed.gives_back.lock() = Some(ClientKey::make().to_text().into_bytes());
    let data = DataDir::new();

    let unkept_error = read_or_make(&unkept, &data.lock()).unwrap_err();
    let changed_error = read_or_make(&changed, &data.lock()).unwrap_err();

    assert!(matches!(&unkept_error, KeyError::Store(error) if *error == refused()), "{unkept_error:?}");
    assert!(matches!(changed_error, KeyError::NotKept), "{changed_error:?}");
    for store in [unkept, changed] {
        assert_eq!(*store.earlier.lock(), Some(key.to_text().into_bytes()));
        assert!(!store.asked().contains(&Asked::DeleteEarlier));
    }
}

#[test]
fn a_moved_key_is_used_though_its_earlier_entry_cant_be_deleted() {
    let key = ClientKey::make();
    let store = Fake::holding(None, Some(&key)).failing(Asked::DeleteEarlier, refused());
    let data = DataDir::new();

    let used = read_or_make(&store, &data.lock()).unwrap();

    assert_eq!(used.public(), key.public());
    assert_eq!(store.kept(), Some(key.to_text()));
}

/// A store that's locked, refuses or isn't running may hold the app's key, so no other key takes its place.
#[test]
fn no_key_is_made_or_moved_while_the_store_fails() {
    let data = DataDir::new();
    let failures = [failed(), refused(), StoreError::Ambiguous];

    for (asked, error) in
        [Asked::Read, Asked::ReadEarlier].into_iter().flat_map(|asked| failures.clone().map(|e| (asked, e)))
    {
        let store = Fake::holding(None, None).failing(asked, error.clone());

        let refusal = read_or_make(&store, &data.lock()).unwrap_err();

        assert!(matches!(&refusal, KeyError::Store(said) if *said == error), "{asked:?}: {refusal:?}");
        assert!(store.kept().is_none(), "{asked:?} failing with {error:?}");
        assert!(!store.asked().contains(&Asked::Write), "{asked:?} failing with {error:?}");
    }
}

/// What isn't a key may still be the app's identity to someone who can read it, so it's never written over.
#[test]
fn a_key_that_cant_be_read_is_never_replaced() {
    let unreadable = || Some(b"not a key".to_vec());
    let kept = Fake::default();
    *kept.kept.lock() = unreadable();
    let earlier = Fake::default();
    *earlier.earlier.lock() = unreadable();
    let data = DataDir::new();

    for store in [kept, earlier] {
        let refusal = read_or_make(&store, &data.lock()).unwrap_err();

        assert!(matches!(refusal, KeyError::Unreadable { .. }), "{refusal:?}");
        assert!(!store.asked().contains(&Asked::Write), "{:?}", store.asked());
        assert!(!store.asked().contains(&Asked::DeleteEarlier), "{:?}", store.asked());
    }
}

/// Earlier builds kept the app's key in a file while the store refused it, one file for every data directory. Its key
/// isn't moved into the store though this data directory's hub lists it. The app makes a new one, which the hub admits
/// when the app dials it, and leaves the file and the list as they were.
#[test]
fn a_key_an_earlier_version_kept_in_a_file_is_left_alone_though_this_hub_lists_it() {
    let dir = tempfile::tempdir().unwrap();
    let env = |var: &str| {
        let folder = match var {
            ENV_HOME => "data",
            ENV_WORKSPACES => "workspaces",
            ENV_CLIENT_KEYS => "keys",
            _ => return None,
        };
        Some(dir.path().join(folder).to_string_lossy().into_owned())
    };
    let (paths, file) =
        (protocol::paths::resolve(env).unwrap(), protocol::paths::client_key_file(env, "desktop").unwrap());
    let in_file = ClientKey::make();
    for (path, text) in
        [(&file, in_file.to_text()), (&paths.authorized_clients, format!("{} desktop\n", in_file.public()))]
    {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let as_they_were = |path: &Path| std::fs::read(path).unwrap();
    let (file_was, list_was) = (as_they_were(&file), as_they_were(&paths.authorized_clients));
    let store = Fake::default();

    let made = read_or_make(&store, &paths.data_dir.join("client-key.lock")).unwrap();

    assert_ne!(made.public(), in_file.public());
    assert_eq!(store.kept(), Some(made.to_text()));
    assert_eq!(store.asked(), [Asked::Read, Asked::Read, Asked::ReadEarlier, Asked::Write, Asked::Read]);
    assert_eq!(as_they_were(&file), file_was);
    assert_eq!(as_they_were(&paths.authorized_clients), list_was);
}

#[test]
fn a_key_is_made_once_and_then_read() {
    let store = Fake::default();
    let data = DataDir::new();

    let made = read_or_make(&store, &data.lock()).unwrap();
    let read = read_or_make(&store, &data.lock()).unwrap();

    assert_eq!(read.public(), made.public());
    assert_eq!(store.kept(), Some(made.to_text()));
    assert_eq!(store.asked().iter().filter(|asked| **asked == Asked::Write).count(), 1);
}

/// A failure leaves nothing behind, so the next try finds the key the store held all along.
#[test]
fn a_store_that_refused_gives_the_same_key_once_it_answers() {
    let key = ClientKey::make();
    let store = Fake::holding(None, Some(&key)).failing(Asked::ReadEarlier, refused());
    let data = DataDir::new();

    let refusal = read_or_make(&store, &data.lock());
    let used = read_or_make(&store, &data.lock()).unwrap();

    assert!(refusal.is_err());
    assert_eq!(used.public(), key.public());
}

#[test]
fn copies_of_the_app_starting_at_once_agree_on_one_key() {
    let store = Fake::default();
    let data = DataDir::new();

    let used: Vec<String> = std::thread::scope(|scope| {
        let all: Vec<_> =
            (0..4).map(|_| scope.spawn(|| read_or_make(&store, &data.lock()).unwrap().public())).collect();
        all.into_iter().map(|used| used.join().unwrap()).collect()
    });

    assert!(used.iter().all(|public| *public == used[0]), "{used:?}");
    assert_eq!(store.asked().iter().filter(|asked| **asked == Asked::Write).count(), 1);
}

/// Opening the Keychain or Credential Manager only builds the key's entry, reading and writing neither, so this checks
/// what it's built with, which the store reads only once the app runs. Opening the Secret Service connects to it.
#[cfg(any(target_os = "macos", target_os = "windows"))]
#[test]
fn the_system_store_opens_without_reading_or_writing() {
    let opened = crate::open_the_system_store("roundhouse/synthetic/client-key", "client key");

    assert_eq!(opened.err(), None);
}

/// Opens `store` for a [`DeviceKey`], and counts the opens, failing those `fails` says.
fn opening(store: &Arc<Fake>, fails: u64) -> (DeviceKey, Arc<AtomicU64>, DataDir) {
    let (store, opened, data) = (store.clone(), Arc::new(AtomicU64::new(0)), DataDir::new());
    let counted = opened.clone();
    let open = move || {
        if counted.fetch_add(1, Ordering::SeqCst) < fails {
            return Err(failed());
        }
        Ok(Box::new(store.clone()) as Box<dyn Store>)
    };
    (DeviceKey::new(open, data.lock()), opened, data)
}

impl Store for Arc<Fake> {
    fn read(&self) -> Result<Option<Vec<u8>>, StoreError> {
        Fake::read(self)
    }

    fn write(&self, key: &[u8]) -> Result<(), StoreError> {
        Fake::write(self, key)
    }

    fn read_earlier(&self) -> Result<Option<Vec<u8>>, StoreError> {
        Fake::read_earlier(self)
    }

    fn delete_earlier(&self) -> Result<(), StoreError> {
        Fake::delete_earlier(self)
    }
}

/// A store that couldn't be opened, or refused, is for a person to fix, so there's no key until it gives one, and
/// then the store isn't asked again.
#[test]
fn a_device_key_is_asked_for_again_after_a_failure_and_then_kept() {
    let store = Arc::new(Fake::default().failing(Asked::Read, refused()));
    let (key, opened, _data) = opening(&store, 1);

    let unopened = key.key().unwrap_err();
    let refusal = key.key().unwrap_err();
    let made = key.key().unwrap();
    let asked = store.asked().len();
    let again = key.key().unwrap();

    assert!(matches!(&unopened, KeyError::Store(error) if *error == failed()), "{unopened:?}");
    assert!(matches!(&refusal, KeyError::Store(error) if *error == refused()), "{refusal:?}");
    assert_eq!(again.public(), made.public());
    assert_eq!(opened.load(Ordering::SeqCst), 3, "opened anew for each try until it gave the key");
    assert_eq!(store.asked().len(), asked, "not asked once it had given the key");
}

#[test]
fn asks_at_once_ask_the_store_once() {
    let store = Arc::new(Fake::default());
    let (key, opened, _data) = opening(&store, 0);

    let given: Vec<String> = std::thread::scope(|scope| {
        let all: Vec<_> = (0..8).map(|_| scope.spawn(|| key.key().unwrap().public())).collect();
        all.into_iter().map(|given| given.join().unwrap()).collect()
    });

    assert!(given.iter().all(|public| *public == given[0]), "{given:?}");
    assert_eq!(opened.load(Ordering::SeqCst), 1);
}
