//! The clients on the hub's machine that the hub admits over iroh, as `docs/decisions/clients-dial-the-hub.md` says: a
//! file in the hub's data directory with one public key on each line, which a client adds its own to, as SSH's
//! `authorized_keys` works. Only the hub's user can write to the directory, so a client that's listed is the hub's
//! user, which is what reaching the hub's socket proved before. A line is a key and then, if there's one, a name for
//! the client, which only a person reading the file uses. A line that starts with `#` is a comment.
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

/// Puts `key`, with the `name` of the client that holds it, on the list at `path`, unless it's there already. The
/// file is made, with the directory it's in, if there's none, and it's written only by this user. A `name` with a
/// space or a line break in it, which would make two columns of one or two lines of one, is [`DialError::ClientList`].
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

/// Whether the list at `path` has `key`. A list that isn't there has none.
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
