use std::io;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{ToolServerAuth, ToolServerAuthGiven, ToolServerHeader, ToolServerKey};
use serde::{Deserialize, Serialize};

use super::kept::KeptSignIn;
use crate::login_files::{LoginSecret, Stored};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ToolServerSecret {
    OAuth(protocol::client::mcp_oauth::ClientSecret),
    Key(ToolServerKey),
    SignIn(Box<KeptSignIn>),
}

/// A JSON object whose `format` says which form it's in. A form only a newer build knows is kept for it, so a change
/// that only adds a field keeps the form, and one an older build would misread is a new form.
#[derive(Serialize, Deserialize)]
#[serde(tag = "format", rename_all = "snake_case")]
enum Form {
    OAuth {
        secret: protocol::client::mcp_oauth::ClientSecret,
    },
    Key {
        key: ToolServerKey,
    },
    SignIn(Box<KeptSignIn>),
    #[serde(other)]
    Newer,
}

impl LoginSecret for ToolServerSecret {
    const DIR: &'static str = protocol::paths::TOOL_SERVERS_DIR;

    fn to_bytes(&self) -> io::Result<Vec<u8>> {
        let form = match self {
            ToolServerSecret::OAuth(secret) => Form::OAuth { secret: secret.clone() },
            ToolServerSecret::Key(key) => Form::Key { key: key.clone() },
            ToolServerSecret::SignIn(kept) => Form::SignIn(kept.clone()),
        };
        Ok(serde_json::to_vec(&form)?)
    }

    /// What isn't one of the forms, such as one cut short, holds none. A whole sign-in this build can't read is kept,
    /// since `tool-sign-in`'s types may come to check what they read differently without knowing it changes a stored
    /// form.
    fn from_bytes(bytes: Vec<u8>) -> io::Result<Stored<Self>> {
        Ok(match serde_json::from_slice(&bytes) {
            Ok(Form::OAuth { secret }) => Stored::Secret(ToolServerSecret::OAuth(secret)),
            Ok(Form::Key { key }) => Stored::Secret(ToolServerSecret::Key(key)),
            Ok(Form::SignIn(kept)) => Stored::Secret(ToolServerSecret::SignIn(kept)),
            Ok(Form::Newer) => Stored::Newer,
            // Fixed words, since serde's could have some of the file in them, which has tokens in it.
            Err(_) if is_sign_in(&bytes) => {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "a sign-in this build can't read"));
            }
            Err(_) => Stored::Nothing,
        })
    }
}

fn is_sign_in(bytes: &[u8]) -> bool {
    #[derive(Deserialize)]
    struct Named {
        format: String,
    }
    serde_json::from_slice(bytes).is_ok_and(|named: Named| named.format == "sign_in")
}

/// Longer than any key a server gives.
const MAX_KEY_BYTES: usize = 4096;

/// Refused with `InvalidRequest` when the header can't be one, and as [`read_key`] says.
pub(super) fn read(given: ToolServerAuthGiven) -> Result<(ToolServerAuth, Option<ToolServerSecret>), ApiError> {
    match given {
        ToolServerAuthGiven::Key { header, key } => {
            let header = ToolServerHeader::typed(&header)?;
            let secret = ToolServerSecret::Key(read_key(&key)?);
            Ok((ToolServerAuth::Key { header }, Some(secret)))
        }
        ToolServerAuthGiven::Neither => Ok((ToolServerAuth::Neither, None)),
        ToolServerAuthGiven::Unknown => Err(unknown_way()),
    }
}

/// Trimmed, since what's pasted often ends in a line break. Refused with `InvalidRequest` when empty, very long, or
/// with a line break inside, which could end the header and start another. A space inside is kept, as one with its
/// scheme, such as `Bearer`, has.
pub(super) fn read_key(given: &ToolServerKey) -> Result<ToolServerKey, ApiError> {
    let key = given.as_str().trim();
    if key.is_empty() || key.len() > MAX_KEY_BYTES {
        return Err(refused("the key is empty, or longer than any key is"));
    }
    if !key.chars().all(|c| c == ' ' || c.is_ascii_graphic()) {
        return Err(refused("the key has a line break inside, or another character that can't be sent in a header"));
    }
    Ok(ToolServerKey::new(key))
}

/// Refuses a way for a tool server to know who you are that this hub doesn't know, as an invalid request rather than
/// `Unsupported`, which says the hub has no tool servers at all.
pub(super) fn unknown_way() -> ApiError {
    refused("this hub doesn't know that way for an MCP server to know who you are")
}

pub(super) fn refused(message: &str) -> ApiError {
    ApiError::new(ErrorCode::InvalidRequest, message)
}

/// Servers give out a key alone, to be sent as a bearer token, so one in `Authorization` with no space in it is one
/// without its scheme. Any other header holds what its server says it does.
pub(super) fn as_sent(header: &ToolServerHeader, key: &ToolServerKey) -> String {
    let key = key.as_str();
    if header.is_authorization() && !key.contains(' ') { format!("Bearer {key}") } else { key.to_owned() }
}
