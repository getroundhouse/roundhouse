use std::sync::Arc;
use std::time::{Duration, SystemTime};

use credential_command::Listener;
use protocol::model::AwsRole;
use tokio::sync::watch;
use tracing::{info, warn};

use super::exchange::Exchange;

/// Credentials last an hour, which the hub's token says. Tools ask for the next when theirs have 15 minutes left at
/// most, so they're never given any with less.
const GIVEN_FOR: Duration = Duration::from_mins(40);
const LISTEN_AGAIN_AFTER: Duration = Duration::from_secs(1);

protocol::tokens!(
    /// What the command prints for AWS's tools.
    Credentials,
);

/// What the command is told. Its error is for whoever ran the tool.
pub(super) type Answer = Result<Credentials, String>;

/// The credentials every tool in the workspace is given, for the role the hub last set.
pub(super) struct SharedCredentials {
    exchange: Arc<Exchange>,
    role: watch::Receiver<Option<AwsRole>>,
    pub(super) kept: Option<Kept>,
}

pub(super) struct Kept {
    /// What the hub signed for, which can be newer than what it last set.
    role: AwsRole,
    credentials: Credentials,
    /// By the wall clock, since a machine can sleep through an hour.
    pub(super) since: SystemTime,
}

impl SharedCredentials {
    pub(super) fn new(exchange: Arc<Exchange>, role: watch::Receiver<Option<AwsRole>>) -> Self {
        Self { exchange, role, kept: None }
    }

    pub(super) async fn current(&mut self) -> Answer {
        if let Some(kept) = self.kept.as_ref().filter(|kept| self.role.borrow().as_ref() == Some(&kept.role))
            && kept.since.elapsed().is_ok_and(|passed| passed < GIVEN_FOR)
        {
            return Ok(kept.credentials.clone());
        }
        let since = SystemTime::now();
        match self.exchange.credentials().await {
            Ok((role, credentials)) => {
                info!(name: "aws.signed_in", "Got AWS credentials for the project's role");
                self.kept = Some(Kept { role, credentials: credentials.clone(), since });
                Ok(credentials)
            }
            Err(error) => {
                warn!(name: "aws.not_signed_in", %error, "Couldn't get AWS credentials for the project's role");
                Err(error.to_string())
            }
        }
    }
}

/// Answers one tool at a time, so those that ask together share an exchange.
#[expect(clippy::disallowed_methods, reason = "a pause between tries, for a machine that's out of descriptors")]
pub(super) async fn serve(listener: Listener, mut credentials: SharedCredentials) {
    loop {
        match listener.asked().await {
            Ok(mut tool) => {
                let Ok(answer) = serde_json::to_vec(&credentials.current().await) else { continue };
                // One that has stopped waiting needs no answer.
                let _ = tool.answer(&answer).await;
            }
            Err(error) => {
                warn!(name: "aws.unheard", %error, "Couldn't hear a tool ask for AWS credentials");
                tokio::time::sleep(LISTEN_AGAIN_AFTER).await;
            }
        }
    }
}
