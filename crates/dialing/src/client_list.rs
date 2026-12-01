//! The clients on the hub's machine that the hub admits over iroh, as `docs/decisions/clients-dial-the-hub.md` says: a
//! file in the hub's data directory with one public key on each line, which a client adds its own to, as SSH's
//! `authorized_keys` works. Only the hub's user can write to the directory, so a client that's listed is the hub's
//! user, which is what reaching the hub's socket proved before. A client of another machine is listed by the hub as it
//! pairs, with the single-use code from its link, and is the hub's user from then on, as `docs/decisions/clients-dial-the-hub.md`
//! says. A line is a key and then, if there's one, the name the client was listed under, which is the rest of the line,
//! and which a person reads, and which the device list shows. A line that starts with `#` is a comment.
//!
//! The hub reads the file as each client dials, so a client that lists itself just before it dials is admitted
//! without the hub being told.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use iroh::endpoint::{AfterHandshakeOutcome, Connection, EndpointHooks, VarInt};
use protocol::dialing::CLIENT_ALPN;
use tracing::{info, warn};

use crate::DialError;

/// What the hub closes a connection with when its client isn't on the list, as QUIC's application error code, which
/// the client reads in why its connection closed.
pub const NOT_LISTED: u32 = 2;

/// One line of the list: a client's key, and the name it was listed under.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub key: String,
    pub name: String,
}

/// Puts `key`, with the `name` of the client that holds it, on the list at `path`, unless it's there already. The
/// file is made, with the directory it's in, if there's none, and it's written only by this user. A `name` with a line
/// break or another control character in it, which would make two lines of one, is [`DialError::ClientList`].
pub fn add(path: &Path, key: &str, name: &str) -> Result<(), DialError> {
    let failed = |why: String| DialError::ClientList { path: path.to_path_buf(), why };
    if name.trim().is_empty()
        || name.chars().any(char::is_control)
        || key.is_empty()
        || key.contains(char::is_whitespace)
    {
        return Err(failed(format!("{name:?} can't be a client's name")));
    }
    if let Some(dir) = path.parent() {
        private_files::create_dir_all(dir).map_err(|e| failed(e.to_string()))?;
    }
    let _locked = Locked::take(path).map_err(|e| failed(e.to_string()))?;
    if is_listed(path, key).map_err(|e| failed(e.to_string()))? {
        return Ok(());
    }
    let mut file =
        private_files::file_options().create(true).append(true).open(path).map_err(|e| failed(e.to_string()))?;
    file.write_all(format!("{key} {}\n", name.trim()).as_bytes()).map_err(|e| failed(e.to_string()))
}

/// Lists `key` under `name`, in place of the name it was listed under, if it was. A device that pairs is listed under the
/// name it gave, even if its key was already listed, as a client on the hub's machine lists itself. The same rules for
/// `name` as [`add`].
pub fn set_name(path: &Path, key: &str, name: &str) -> Result<(), DialError> {
    let failed = |why: String| DialError::ClientList { path: path.to_path_buf(), why };
    remove(path, key)?;
    add(path, key, name).map_err(|e| failed(e.to_string()))
}

/// Takes `key` off the list at `path`, and returns whether it was there. A client dialing from then on is refused in the
/// handshake. Whoever removes a key closes what it has open, which the list doesn't do.
pub fn remove(path: &Path, key: &str) -> Result<bool, DialError> {
    let failed = |why: String| DialError::ClientList { path: path.to_path_buf(), why };
    let _locked = Locked::take(path).map_err(|e| failed(e.to_string()))?;
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(failed(e.to_string())),
    };
    let is_key = |line: &&str| !line.trim_start().starts_with('#') && line.split_whitespace().next() == Some(key);
    let kept: Vec<&str> = text.lines().filter(|line| !is_key(line)).collect();
    if kept.len() == text.lines().count() {
        return Ok(false);
    }
    let mut written = kept.join("\n");
    if !written.is_empty() {
        written.push('\n');
    }
    crate::private_file::write(path, written.as_bytes()).map_err(|e| failed(e.to_string()))?;
    Ok(true)
}

/// Every client on the list at `path`, in the order they were listed. A list that isn't there has none.
pub fn read(path: &Path) -> Result<Vec<Listed>, DialError> {
    let failed = |why: String| DialError::ClientList { path: path.to_path_buf(), why };
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(parse(&text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(failed(e.to_string())),
    }
}

/// The name `key` is listed under, if it's listed.
pub fn name_of(path: &Path, key: &str) -> Result<Option<String>, DialError> {
    Ok(read(path)?.into_iter().find(|listed| listed.key == key).map(|listed| listed.name))
}

fn parse(text: &str) -> Vec<Listed> {
    text.lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .filter_map(|line| {
            let line = line.trim();
            let (key, name) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
            (!key.is_empty()).then(|| Listed { key: key.to_string(), name: name.trim().to_string() })
        })
        .collect()
}

/// Held while the list is changed by more than one append, so a client that lists itself as another is taken off isn't
/// lost. Let go of as it's dropped.
struct Locked(#[expect(dead_code, reason = "held for its lock, which is let go of as it drops")] std::fs::File);

impl Locked {
    fn take(path: &Path) -> std::io::Result<Self> {
        let lock = path.with_extension("lock");
        let file = private_files::file_options().create(true).truncate(false).write(true).open(lock)?;
        file.lock()?;
        Ok(Self(file))
    }
}

/// Whether the list at `path` has `key`. A list that isn't there has none.
fn is_listed(path: &Path, key: &str) -> std::io::Result<bool> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    Ok(parse(&text).iter().any(|listed| listed.key == key))
}

/// Refuses, in the handshake, a client whose key isn't on the list, and lets through any other connection, which a
/// worker's is: the hub admits one by the ticket it says on its first stream.
#[derive(Debug)]
pub(crate) struct OnTheList {
    path: PathBuf,
}

impl OnTheList {
    pub(crate) fn new(path: &Path) -> Self {
        Self { path: path.to_path_buf() }
    }
}

impl EndpointHooks for OnTheList {
    async fn after_handshake<'a>(&'a self, connection: &'a Connection) -> AfterHandshakeOutcome {
        if connection.alpn() != CLIENT_ALPN {
            return AfterHandshakeOutcome::Accept;
        }
        let key = connection.remote_id().to_string();
        let path = self.path.clone();
        let wanted = key.clone();
        let listed = tokio::task::spawn_blocking(move || is_listed(&path, &wanted))
            .await
            .map_err(std::io::Error::other)
            .and_then(|listed| listed);
        match listed {
            Ok(true) => {
                info!(name: "client.admitted", client = %key, "Admitted a client by its key");
                AfterHandshakeOutcome::Accept
            }
            Ok(false) => {
                warn!(name: "client.not_listed", client = %key, "Refused a client whose key isn't on the hub's list");
                AfterHandshakeOutcome::Reject {
                    error_code: VarInt::from_u32(NOT_LISTED),
                    reason: b"not listed".to_vec(),
                }
            }
            // Refused too, since a list the hub can't read lists no one.
            Err(e) => {
                warn!(name: "client.list_unread", error = %e, "Refused a client, since the hub can't read its list");
                AfterHandshakeOutcome::Reject {
                    error_code: VarInt::from_u32(NOT_LISTED),
                    reason: b"list unread".to_vec(),
                }
            }
        }
    }
}
