//! The clients on the hub's machine that the hub admits over iroh, as `docs/decisions/clients-dial-the-hub.md` says,
//! listed by key as in SSH's `authorized_keys`. Only the hub's user can write to the data directory, so a listed client
//! is the hub's user. The hub reads the file as each client dials, so one that lists itself first is admitted at once.
//! A line is a key and then the name it was listed under. The hub lists a client of another machine as it pairs.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use iroh::endpoint::{AfterHandshakeOutcome, Connection, ConnectionError, EndpointHooks, VarInt};
use protocol::dialing::CLIENT_ALPN;
use tracing::{info, warn};

use crate::DialError;

pub const NOT_LISTED: u32 = 2;

/// Whether `error` is the hub closing a connection because its client isn't listed, which can be as the dial is made, as
/// its stream opens, or as it's used.
#[must_use]
pub fn not_listed(error: &ConnectionError) -> bool {
    matches!(error, ConnectionError::ApplicationClosed(closed) if closed.error_code == NOT_LISTED.into())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub key: String,
    pub name: String,
}

/// A `name` with a control character in it, which would break the file's lines, or none, is [`DialError::ClientList`].
pub fn add(path: &Path, key: &str, name: &str) -> Result<(), DialError> {
    let failed = |why: String| DialError::ClientList { path: path.to_path_buf(), why };
    check(path, key, name)?;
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

/// Lists `key` under `name`, replacing the name it was listed under, in one rewrite under one lock, so a connected client
/// is never off the list meanwhile. The same rules for `name` as [`add`].
pub fn set_name(path: &Path, key: &str, name: &str) -> Result<(), DialError> {
    let failed = |why: String| DialError::ClientList { path: path.to_path_buf(), why };
    check(path, key, name)?;
    if let Some(dir) = path.parent() {
        private_files::create_dir_all(dir).map_err(|e| failed(e.to_string()))?;
    }
    let _locked = Locked::take(path).map_err(|e| failed(e.to_string()))?;
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(failed(e.to_string())),
    };
    let listed = format!("{key} {}", name.trim());
    let mut written = String::new();
    let mut replaced = false;
    for line in text.lines() {
        if !is_key(key, line) {
            written += line;
        } else if replaced {
            continue;
        } else {
            written += &listed;
            replaced = true;
        }
        written.push('\n');
    }
    if !replaced {
        written += &listed;
        written.push('\n');
    }
    crate::private_file::write(path, written.as_bytes()).map_err(|e| failed(e.to_string()))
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
    let kept: Vec<&str> = text.lines().filter(|line| !is_key(key, line)).collect();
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

/// Whether `key` and `name` can be a line of the list: neither is empty, and neither would make two lines of one.
fn check(path: &Path, key: &str, name: &str) -> Result<(), DialError> {
    if name.trim().is_empty()
        || name.chars().any(char::is_control)
        || key.is_empty()
        || key.contains(char::is_whitespace)
    {
        return Err(DialError::ClientList {
            path: path.to_path_buf(),
            why: format!("{name:?} can't be a client's name"),
        });
    }
    Ok(())
}

fn is_key(key: &str, line: &str) -> bool {
    !line.trim_start().starts_with('#') && line.split_whitespace().next() == Some(key)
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

/// Held while the list changes by more than one append, so a client that lists itself as another is taken off isn't lost.
struct Locked(#[expect(dead_code, reason = "held for its lock, which is let go of as it drops")] std::fs::File);

impl Locked {
    fn take(path: &Path) -> std::io::Result<Self> {
        let lock = path.with_extension("lock");
        let file = private_files::file_options().create(true).truncate(false).write(true).open(lock)?;
        file.lock()?;
        Ok(Self(file))
    }
}

fn is_listed(path: &Path, key: &str) -> std::io::Result<bool> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    Ok(parse(&text).iter().any(|listed| listed.key == key))
}

/// Lets through a worker's connection, which the hub admits by the ticket it says on its first stream.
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
