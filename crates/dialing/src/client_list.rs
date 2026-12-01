//! The clients on the hub's machine that the hub admits over iroh, as `docs/decisions/clients-dial-the-hub.md` says,
//! listed by key as in SSH's `authorized_keys`. Only the hub's user can write to the data directory, so a listed client
//! is the hub's user. The hub reads the file as each client dials, so one that lists itself first is admitted at once.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use iroh::endpoint::{AfterHandshakeOutcome, Connection, EndpointHooks, VarInt};
use protocol::dialing::CLIENT_ALPN;
use tracing::{info, warn};

use crate::DialError;

pub const NOT_LISTED: u32 = 2;

/// A `name` with whitespace in it would break the file's columns or lines, so it's [`DialError::ClientList`].
pub fn add(path: &Path, key: &str, name: &str) -> Result<(), DialError> {
    let failed = |why: String| DialError::ClientList { path: path.to_path_buf(), why };
    if name.is_empty() || name.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(failed(format!("{name:?} can't be a client's name")));
    }
    if is_listed(path, key).map_err(|e| failed(e.to_string()))? {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        private_files::create_dir_all(dir).map_err(|e| failed(e.to_string()))?;
    }
    // One write, appended, so clients that list themselves at the same moment don't take each other's lines apart.
    let mut file =
        private_files::file_options().create(true).append(true).open(path).map_err(|e| failed(e.to_string()))?;
    file.write_all(format!("{key} {name}\n").as_bytes()).map_err(|e| failed(e.to_string()))
}

fn is_listed(path: &Path, key: &str) -> std::io::Result<bool> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    Ok(text
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .any(|line| line.split_whitespace().next() == Some(key)))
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
                info!(name: "client.admitted", client = %key, "Admitted a client on the hub's machine by its key");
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
