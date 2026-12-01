//! Where this process's client key comes from, which is its identity to every hub on this machine, as
//! `docs/decisions/clients-dial-the-hub.md` says. The command line keeps its secret key in a file only its user can read,
//! outside every hub's data directory, one for the user, since each hub lists the keys it admits itself. The desktop app
//! keeps its own in the system's credential store, which it reads before it connects and hands to [`KeyGiven`], and
//! falls back to a file of its own where that store refuses it. A test points the files elsewhere with
//! [`protocol::paths::ENV_CLIENT_KEYS`], or [`use_client_keys`].

use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use dialing::ClientKey;
use parking_lot::{Condvar, Mutex};

/// How long a client that's waiting for the app to give it its key waits, before it keeps one in a file as the command
/// line does.
const WAITS_FOR_THE_APP: Duration = Duration::from_secs(10);

/// Makes each partial file's name its own.
static MADE: AtomicU64 = AtomicU64::new(0);

/// The name the command line's key has, and a client that isn't the app's.
const CLI: &str = "cli";

/// Where the key comes from.
#[derive(Clone)]
pub struct ClientKeys(Source);

#[derive(Clone)]
enum Source {
    /// A file, `name.key`, in the directory [`protocol::paths::client_key_file`] says.
    File(&'static str),
    /// The file at this path.
    At(std::path::PathBuf),
    /// What the app gives, or a file called `name` if it gives none.
    Given(Arc<Given>, &'static str),
}

#[derive(Default)]
struct Given {
    state: Mutex<Asked>,
    given: Condvar,
}

/// Whether the app has said what its key is.
#[derive(Default)]
enum Asked {
    #[default]
    Waiting,
    Given(Box<ClientKey>),
    /// The credential store gave none.
    Refused,
}

/// What the app gives its key with.
pub struct KeyGiven(Arc<Given>);

impl ClientKeys {
    /// A key kept in the file `name.key` where client keys are, made with its directory if there's none.
    #[must_use]
    pub fn in_file(name: &'static str) -> Self {
        Self(Source::File(name))
    }

    /// A key kept in the file at `path`, as a test keeps one apart from the user's.
    #[must_use]
    pub fn in_file_at(path: std::path::PathBuf) -> Self {
        Self(Source::At(path))
    }

    /// A key the app gives, once it has read it from its credential store, or, if it gives none, one kept in a file called
    /// `name`.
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

    /// The key a hub that isn't on this machine knows this client by, which it lists when the client pairs. A key kept in
    /// a file would be one the hub never listed, so unlike [`ClientKeys::key`] this waits for as long as the app takes
    /// to give its key, and is an error if the credential store refuses it.
    fn paired_key(&self) -> io::Result<ClientKey> {
        let Source::Given(given, _) = &self.0 else { return self.key() };
        let mut state = given.state.lock();
        given.given.wait_while(&mut state, |asked| matches!(asked, Asked::Waiting));
        match &*state {
            Asked::Given(key) => Ok(ClientKey::clone(key)),
            Asked::Waiting | Asked::Refused => Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the system's credential store didn't give the app's key, which a paired hub knows it by",
            )),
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
    /// Gives the key the app read from, or made and kept in, its credential store.
    pub fn give(&self, key: ClientKey) {
        self.say(Asked::Given(Box::new(key)));
    }

    /// Says the credential store gave none, so clients keep one in a file.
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

/// Has every client of this process use `keys`, as the app does once it has its own. Returns whether it was taken, which
/// it's not if the process already chose, or a client has already used the command line's.
pub fn use_client_keys(keys: ClientKeys) -> bool {
    KEYS.set(keys).is_ok()
}

/// The key a client of this process dials with, and the name the hub's list gives it.
pub(crate) fn client_key() -> io::Result<(ClientKey, String)> {
    let keys = KEYS.get_or_init(|| ClientKeys::in_file(CLI));
    Ok((keys.key()?, keys.name()))
}

/// The key this process pairs with hubs on other machines with, and dials them by: the one it dials its own hub with, as
/// the owner decided. The app's waits for the credential store to give it, for as long as that takes, and is an error
/// if it refuses, since a key in a file would be unlisted on a paired hub, and refused.
pub fn paired_key() -> io::Result<ClientKey> {
    KEYS.get_or_init(|| ClientKeys::in_file(CLI)).paired_key()
}

fn key_in_file(name: &str) -> io::Result<ClientKey> {
    let path = protocol::paths::client_key_file(|var| std::env::var(var).ok(), name).map_err(io::Error::other)?;
    read_or_make(&path)
}

/// The key in the file at `path`, made, with its directory, if there's none. Written whole and linked into place, so
/// clients that start together agree on one and none reads half of one, and readable only by its user.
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

    /// Clients that start together on one machine share the key the first made, and it's kept for the next.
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

    /// A paired hub knows the app by the key the store gives, so it's waited for, and a refusal is an error, not a file.
    #[test]
    fn a_paired_dial_waits_for_the_stores_key_and_never_uses_a_file() {
        let (keys, given) = ClientKeys::given_or_in_file("desktop");
        let key = ClientKey::make();
        let (asking_now, started) = std::sync::mpsc::channel();
        let waited = std::thread::scope(|scope| {
            let asking = scope.spawn(|| {
                asking_now.send(()).unwrap();
                keys.paired_key()
            });
            started.recv().unwrap();
            // Whether it was asked before or after, the key the store gives is the one it returns, not one kept in a file.
            given.give(key.clone());
            asking.join().unwrap()
        });
        assert_eq!(waited.unwrap().public(), key.public());

        let (refused_keys, refused) = ClientKeys::given_or_in_file("desktop");
        refused.refuse();
        assert_eq!(refused_keys.paired_key().unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    }

    /// The app's key is the one it gives, and one kept in a file where it gives none.
    #[test]
    fn the_app_gives_its_key_or_leaves_it_to_a_file() {
        let (keys, given) = ClientKeys::given_or_in_file("desktop");
        let key = ClientKey::make();
        given.give(key.clone());
        assert_eq!(keys.key().unwrap().public(), key.public());
    }
}
