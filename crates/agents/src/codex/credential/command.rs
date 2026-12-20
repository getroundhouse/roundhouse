use std::io::{self, Read as _, Write as _};
use std::net::{Ipv4Addr, TcpStream};
use std::process::ExitCode;
use std::time::Duration;

use protocol::event::{FailureKind, RequestFailure};
use protocol::model::LoginToken;
use serde::{Deserialize, Serialize};

pub(super) const HANDLE: &str = "ROUNDHOUSE_CODEX_CREDENTIAL";
pub(in crate::codex) const PROVIDER: &str = "roundhouse_chatgpt";
// Leave the helper time to report a lost connection before Codex stops it at 30 seconds.
pub(super) const WITHIN: Duration = Duration::from_secs(25);

/// Codex includes the command's stderr in its turn error. Never pass through the hub's message or a socket error.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "roundhouse_codex_login", rename_all = "snake_case")]
pub(super) enum Failure {
    Account,
    Renewal,
    Unreachable,
}

/// The app-server puts the helper's stderr after the executable path and exit status.
pub(in crate::codex) fn failure(message: &str) -> Option<RequestFailure> {
    let command = message.strip_prefix("provider auth command ")?;
    let (_, report) = command.rsplit_once(": ")?;
    let (kind, message) = match serde_json::from_str::<Failure>(report).ok()? {
        Failure::Account => (
            FailureKind::SignIn,
            "Check this chat’s ChatGPT account in Settings → Agents. If it’s disconnected, choose Connect again.",
        ),
        Failure::Renewal => (FailureKind::Unknown, "The hub couldn’t renew access to ChatGPT. Try again."),
        Failure::Unreachable => (FailureKind::Unknown, "Codex couldn’t get a login from the worker. Try again."),
    };
    Some(RequestFailure { http_status: None, kind, message: message.into(), resets_at_ms: None })
}

/// The worker binary's hidden command. Never let a partial answer be taken for a credential.
pub fn print_credential(env: impl FnOnce(&str) -> Option<String>) -> io::Result<ExitCode> {
    match receive(&env(HANDLE).unwrap_or_default()) {
        Ok((token, stream)) => {
            write_credential(&token, stream, io::stdout().lock())?;
            Ok(ExitCode::SUCCESS)
        }
        Err(reason) => {
            serde_json::to_writer(io::stderr().lock(), &reason)?;
            Ok(ExitCode::FAILURE)
        }
    }
}

pub(super) fn write_credential(token: &LoginToken, mut stream: TcpStream, mut out: impl io::Write) -> io::Result<()> {
    let wrote = out.write_all(token.as_str().as_bytes()).and_then(|()| out.flush());
    let _ = stream.write_all(&[u8::from(wrote.is_ok())]);
    wrote
}

pub(super) fn receive(handle: &str) -> Result<(LoginToken, TcpStream), Failure> {
    let (reply, stream) = request(handle).map_err(|_| Failure::Unreachable)?;
    let token = serde_json::from_slice::<Result<LoginToken, Failure>>(&reply).map_err(|_| Failure::Unreachable)??;
    if token.as_str().is_empty() || !token.as_str().as_bytes().iter().all(u8::is_ascii_graphic) {
        return Err(Failure::Unreachable);
    }
    Ok((token, stream))
}

fn request(handle: &str) -> io::Result<(Vec<u8>, TcpStream)> {
    let invalid = || io::Error::other("no credential for this Codex launch");
    let (port, key) = handle.split_once(':').ok_or_else(invalid)?;
    let port = port.parse::<u16>().map_err(|_| invalid())?;
    let key = uuid::Uuid::try_parse(key).map_err(|_| invalid())?;
    let mut stream = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), WITHIN)?;
    stream.set_read_timeout(Some(WITHIN))?;
    stream.set_write_timeout(Some(WITHIN))?;
    stream.write_all(key.as_bytes())?;
    let mut length = [0; 4];
    stream.read_exact(&mut length)?;
    let length = u32::from_be_bytes(length) as usize;
    // The largest entire token response the hub accepts.
    if !(1..=256 * 1024).contains(&length) {
        return Err(invalid());
    }
    let mut reply = vec![0; length];
    stream.read_exact(&mut reply)?;
    Ok((reply, stream))
}
