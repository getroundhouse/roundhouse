use std::fmt;
use std::io::{self, BufRead};
use std::net::SocketAddr;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};

use super::WorkerProtocol;

/// It names the hub's relay and its direct addresses, so neither side publishes its addresses to n0's address lookup.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Ticket {
    pub hub: HubAddress,
    pub secret: TicketSecret,
    /// Goes at worker protocol 8. Selects Worker 7 for preflight while workspace workers still dial JSON.
    #[serde(default, skip_serializing_if = "WorkerProtocol::is_legacy")]
    pub protocol: WorkerProtocol,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct HubAddress {
    /// As iroh writes it.
    pub key: String,
    /// A worker given none dials the direct addresses only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub direct: Vec<SocketAddr>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(transparent)]
pub struct TicketSecret(String);

impl TicketSecret {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<String> for TicketSecret {
    fn from(secret: String) -> Self {
        Self(secret)
    }
}

impl fmt::Debug for TicketSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TicketSecret(..)")
    }
}

/// One word that a command line, an environment variable or a file holds as it is: its JSON, in unpadded base64url. A
/// provider only passes it on, so it can't depend on what's in it.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(transparent)]
pub struct WorkerTicket(String);

impl WorkerTicket {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The ticket as one line for `worker --ticket -`. On macOS another process can inherit the pipe's writing end
    /// before it's marked close-on-exec, so it can hold the pipe open after the sender closes its copy.
    pub fn line_for_stdin(&self) -> String {
        format!("{}\n", self.0.trim_end())
    }

    /// Reads one ticket without waiting for the pipe to close. Also accepts a ticket followed immediately by EOF.
    pub fn from_stdin(mut input: impl BufRead) -> io::Result<Self> {
        let mut line = String::new();
        input.read_line(&mut line)?;
        Ok(Self(line))
    }

    pub fn read(&self) -> Result<Ticket, TicketError> {
        let json = URL_SAFE_NO_PAD.decode(self.0.trim()).map_err(|_| TicketError::NotBase64)?;
        serde_json::from_slice(&json).map_err(|e| TicketError::NotATicket(e.to_string()))
    }
}

impl From<&Ticket> for WorkerTicket {
    #[expect(clippy::expect_used, reason = "a ticket is strings and addresses, which always serialize")]
    fn from(ticket: &Ticket) -> Self {
        Self(URL_SAFE_NO_PAD.encode(serde_json::to_vec(ticket).expect("a ticket serializes")))
    }
}

impl From<String> for WorkerTicket {
    fn from(ticket: String) -> Self {
        Self(ticket)
    }
}

impl fmt::Debug for WorkerTicket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("WorkerTicket(..)")
    }
}

#[derive(thiserror::Error, Debug, PartialEq, Eq)]
pub enum TicketError {
    #[error("the ticket isn't base64url")]
    NotBase64,
    #[error("the ticket doesn't hold a ticket: {0}")]
    NotATicket(String),
}
