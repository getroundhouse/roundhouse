//! A client's key is its identity to every hub on this machine, so it's kept outside every hub's data directory. The
//! desktop app keeps its own in the system's credential store, and falls back to a file where the store refuses it.

use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use dialing::ClientKey;
use parking_lot::{Condvar, Mutex};

const WAITS_FOR_THE_APP: Duration = Duration::from_secs(10);

static MADE: AtomicU64 = AtomicU64::new(0);

/// The command line's key, which every client but the app's uses.
const CLI: &str = "cli";

#[derive(Clone)]
pub struct ClientKeys(Source);

#[derive(Clone)]
enum Source {
    File(&'static str),
    At(std::path::PathBuf),
    Given(Arc<Given>, &'static str),
}

#[derive(Default)]
struct Given {
    state: Mutex<Asked>,
    given: Condvar,
}

#[derive(Default)]
enum Asked {
    #[default]
    Waiting,
    Given(Box<ClientKey>),
    Refused,
}

pub struct KeyGiven(Arc<Given>);

impl ClientKeys {
    #[must_use]
    pub fn in_file(name: &'static str) -> Self {
        Self(Source::File(name))
    }

    #[must_use]
    pub fn in_file_at(path: std::path::PathBuf) -> Self {
        Self(Source::At(path))
    }

    #[must_use]
    pub fn given_or_in_file(name: &'static str) -> (Self, KeyGiven) {
        let given = Arc::new(Given::default());
        (Self(Source::Given(given.clone(), name)), KeyGiven(given))
    }

    /// What the hub's list calls this process's client, which is the name its key is kept under, `cli` or `desktop`:
    /// the client that holds the key, whatever a connection of it is for.
    fn name(&self) -> String {
        match &self.0 {
            Source::File(name) | Source::Given(_, name) => (*name).to_string(),
            Source::At(path) => {
                path.file_stem().map_or_else(|| CLI.to_string(), |stem| stem.to_string_lossy().into_owned())
            }
        }
    }

    fn key(&self) -> io::Result<ClientKey> {
        match &self.0 {
            Source::File(name) => key_in_file(name),
            Source::At(path) => read_or_make(path),
            Source::Given(given, name) => {
                let mut state = given.state.lock();
                given.given.wait_while_for(&mut state, |asked| matches!(asked, Asked::Waiting), WAITS_FOR_THE_APP);
                match &*state {
                    Asked::Given(key) => Ok(ClientKey::clone(key)),
                    Asked::Waiting | Asked::Refused => {
                        drop(state);
                        key_in_file(name)
                    }
                }
            }
        }
    }
}

impl KeyGiven {
    pub fn give(&self, key: ClientKey) {
        self.say(Asked::Given(Box::new(key)));
    }

    pub fn refuse(&self) {
        self.say(Asked::Refused);
    }

    fn say(&self, asked: Asked) {
        let mut state = self.0.state.lock();
        if matches!(*state, Asked::Waiting) {
            *state = asked;
        }
        self.0.given.notify_all();
    }
}

static KEYS: OnceLock<ClientKeys> = OnceLock::new();

/// `false` if the process already chose, or a client has already used the command line's key.
pub fn use_client_keys(keys: ClientKeys) -> bool {
    KEYS.set(keys).is_ok()
}

pub(crate) fn client_key() -> io::Result<(ClientKey, String)> {
    let keys = KEYS.get_or_init(|| ClientKeys::in_file(CLI));
    Ok((keys.key()?, keys.name()))
}

fn key_in_file(name: &str) -> io::Result<ClientKey> {
    let path = protocol::paths::client_key_file(|var| std::env::var(var).ok(), name).map_err(io::Error::other)?;
    read_or_make(&path)
}

/// Written whole and linked into place, so clients that start together agree on one, and none reads half of one.
fn read_or_make(path: &Path) -> io::Result<ClientKey> {
    let bad = |e: dialing::DialError| io::Error::new(io::ErrorKind::InvalidData, format!("{}: {e}", path.display()));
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

    #[test]
    fn the_app_gives_its_key_or_leaves_it_to_a_file() {
        let (keys, given) = ClientKeys::given_or_in_file("desktop");
        let key = ClientKey::make();
        given.give(key.clone());
        assert_eq!(keys.key().unwrap().public(), key.public());
    }
}
