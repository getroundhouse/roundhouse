use protocol::event::diagnostic::{Completion, Stage};
use tokio::io::AsyncReadExt as _;
use tokio::net::TcpStream;

use crate::credentials::Attempt;

/// The socket accepting a reply doesn't prove the command wrote its stdout. Wait for
/// the command's acknowledgement off the path that serves the next lookup.
pub(super) async fn completion(mut connection: TcpStream, attempt: Attempt, supply: Option<u64>) {
    let result = match tokio::time::timeout(super::command::WITHIN, connection.read_u8()).await {
        Ok(Ok(1)) => Completion::Sent,
        Ok(Ok(0)) => Completion::Failed,
        Err(_) => Completion::TimedOut,
        Ok(_) => Completion::Unknown,
    };
    attempt.completed(supply, Stage::Write, result);
}
