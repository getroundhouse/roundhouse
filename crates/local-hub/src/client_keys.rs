//! A client's key is its identity to every hub on this machine, so it's kept outside every hub's data directory. The
//! command line keeps its key in a file. The desktop app keeps its key only in the system's credential store, and
//! dials no hub while the store can't give it.

use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use client_core::ClientError;
use client_endpoint::ClientKey;

static MADE: AtomicU64 = AtomicU64::new(0);

/// The command line's key, which every client but the app's uses.
const CLI: &str = "cli";

#[derive(Clone)]
pub struct ClientKeys(Source);

/// Where a client keeps its key other than in a file, such as the desktop app in the system's credential store, asked
/// on every dial.
type Kept = Arc<dyn Fn() -> Result<ClientKey, String> + Send + Sync>;

#[derive(Clone)]
enum Source {
    File(&'static str),
    At(std::path::PathBuf),
    Kept(&'static str, Kept),
}

impl ClientKeys {
    #[must_use]
    pub fn in_file(name: &'static str) -> Self {
        Self(Source::File(name))
    }

    #[must_use]
    pub fn in_file_at(path: std::path::PathBuf) -> Self {
        Self(Source::At(path))
    }

    /// The key `key` gives, listed as `name`, with no file in its place whatever it says. It blocks while its store
    /// answers, such as while it asks the person to unlock it, so it's never asked on a UI thread. It's asked on every
    /// dial, and remembers the key once its store has given it. An error says what a person has to fix.
    #[must_use]
    pub fn kept(name: &'static str, key: impl Fn() -> Result<ClientKey, String> + Send + Sync + 'static) -> Self {
        Self(Source::Kept(name, Arc::new(key)))
    }

    /// What the hub's list calls this process's client, which is the name its key is kept under, `cli` or `desktop`:
    /// the client that holds the key, whatever a connection of it is for.
    fn name(&self) -> String {
        match &self.0 {
            Source::File(name) | Source::Kept(name, _) => (*name).to_string(),
            Source::At(path) => {
                path.file_stem().map_or_else(|| CLI.to_string(), |stem| stem.to_string_lossy().into_owned())
            }
        }
    }

    fn key(&self) -> Result<ClientKey, ClientError> {
        match &self.0 {
            Source::File(name) => Ok(key_in_file(name)?),
            Source::At(path) => Ok(read_or_make(path)?),
            Source::Kept(_, key) => key().map_err(ClientError::NoKey),
        }
    }
}

static KEYS: OnceLock<ClientKeys> = OnceLock::new();

/// `false` if the process already chose, or a client has already used the command line's key.
pub fn use_client_keys(keys: ClientKeys) -> bool {
    KEYS.set(keys).is_ok()
}

pub(crate) fn client_key() -> Result<(ClientKey, String), ClientError> {
    let keys = KEYS.get_or_init(|| ClientKeys::in_file(CLI));
    Ok((keys.key()?, keys.name()))
}

/// The key this process pairs with hubs on other machines with, and dials them by: the one it dials its own hub with.
/// [`ClientError::NoKey`] where the store the app keeps it in can't give it.
pub fn paired_key() -> Result<ClientKey, ClientError> {
    KEYS.get_or_init(|| ClientKeys::in_file(CLI)).key()
}

fn key_in_file(name: &str) -> io::Result<ClientKey> {
    let path = protocol::paths::client_key_file(|var| std::env::var(var).ok(), name).map_err(io::Error::other)?;
    read_or_make(&path)
}

/// Written whole and linked into place, so clients that start together agree on one, and none reads half of one.
fn read_or_make(path: &Path) -> io::Result<ClientKey> {
    let bad =
        |e: client_endpoint::DialError| io::Error::new(io::ErrorKind::InvalidData, format!("{}: {e}", path.display()));
    match std::fs::read_to_string(path) {
        Ok(text) => return ClientKey::from_text(&text).map_err(bad),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    if let Some(dir) = path.parent() {
        private_files::create_dir_all(dir)?;
    }
    let unique = format!("partial-{}-{}", std::process::id(), MADE.fetch_add(1, Ordering::Relaxed));
    let partial = path.with_extension(unique);
    {
        use std::io::Write as _;
        let mut file = private_files::file_options().write(true).create_new(true).open(&partial)?;
        file.write_all(ClientKey::make().to_text().as_bytes())?;
        file.sync_all()?;
    }
    let linked = std::fs::hard_link(&partial, path);
    let _ = std::fs::remove_file(&partial);
    match linked {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    ClientKey::from_text(&std::fs::read_to_string(path)?).map_err(bad)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_made_once_and_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config").join("cli.key");

        let made: Vec<String> = std::thread::scope(|scope| {
            let all: Vec<_> = (0..8).map(|_| scope.spawn(|| read_or_make(&path).unwrap().public())).collect();
            all.into_iter().map(|made| made.join().unwrap()).collect()
        });

        assert!(made.iter().all(|public| *public == made[0]), "{made:?}");
        assert_eq!(read_or_make(&path).unwrap().public(), made[0]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }

    /// A key its store can't give is for a person to fix, so the app says why and waits rather than dialing again.
    #[test]
    fn a_kept_key_its_store_cant_give_needs_a_person() {
        let key = ClientKey::make();
        let given = key.clone();
        let locked = ClientKeys::kept("desktop", || Err("the store is locked".to_string()));
        let kept = ClientKeys::kept("desktop", move || Ok(given.clone()));

        let refused = locked.key().unwrap_err();

        assert!(matches!(&refused, ClientError::NoKey(why) if why == "the store is locked"), "{refused:?}");
        assert!(refused.needs_a_person());
        assert_eq!(kept.key().unwrap().public(), key.public());
        assert_eq!(kept.name(), "desktop");
    }
}
