use std::io;
use std::path::Path;
use std::sync::Arc;

use aws_sts::Sts;
use credential_command::Listener;
use process::{Environment, Program};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::AwsRole;
use tokio::sync::{Mutex, watch};
use tokio::task::AbortHandle;
use tracing::warn;

use super::credentials::{SharedCredentials, serve};
use super::exchange::Exchange;
use super::files::{CONFIG_FILE, CREDENTIALS_FILE, Files, NO_MACHINE_ROLE, READS_CONFIG};
use crate::tools::HubCalls;

/// The program and arguments, after which the helper is given the worker's directory of files. The worker's own
/// binary, whose hidden command runs [`print_aws_credentials`](super::print_aws_credentials).
#[derive(Clone, Debug)]
pub struct AwsCredentialHelper(pub Program);

/// AWS's tools take each of these over the config's default profile, or for a region over the profile's, or in its
/// place where the config couldn't be written.
const INSTEAD_OF_THE_ROLE: [&str; 20] = [
    "AWS_ACCESS_KEY",
    "AWS_ACCESS_KEY_ID",
    "AWS_SECRET_KEY",
    "AWS_SECRET_ACCESS_KEY",
    "AWS_SESSION_TOKEN",
    "AWS_SECURITY_TOKEN",
    "AWS_CREDENTIAL_EXPIRATION",
    "AWS_CREDENTIAL_FILE",
    "AWS_BEARER_TOKEN_BEDROCK",
    "AWS_PROFILE",
    "AWS_DEFAULT_PROFILE",
    "AWS_ROLE_ARN",
    "AWS_ROLE_SESSION_NAME",
    "AWS_WEB_IDENTITY_TOKEN_FILE",
    "AWS_CONTAINER_CREDENTIALS_RELATIVE_URI",
    "AWS_CONTAINER_CREDENTIALS_FULL_URI",
    "AWS_CONTAINER_AUTHORIZATION_TOKEN",
    "AWS_CONTAINER_AUTHORIZATION_TOKEN_FILE",
    "AWS_REGION",
    "AWS_DEFAULT_REGION",
];

pub(crate) struct AwsEnvironment {
    files: Files,
    exchange: Arc<Exchange>,
    /// As the hub last set it, whether or not the files could be written. `None` leaves the machine's login.
    role: watch::Sender<Option<AwsRole>>,
    /// `None` until the first role. Held while the files are written.
    serving: Mutex<Option<Serving>>,
}

struct Serving {
    handle: String,
    task: AbortHandle,
}

impl Drop for Serving {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl AwsEnvironment {
    pub(crate) fn new(state_dir: &Path, helper: &AwsCredentialHelper, hub: Arc<HubCalls>) -> Self {
        Self::exchanging(state_dir, helper, Exchange::new(hub, Sts::default()))
    }

    pub(super) fn exchanging(state_dir: &Path, helper: &AwsCredentialHelper, exchange: Exchange) -> Self {
        let (files, exchange) = (Files::new(state_dir, &helper.0), Arc::new(exchange));
        Self { files, exchange, role: watch::Sender::default(), serving: Mutex::default() }
    }

    pub(super) fn credentials(&self) -> SharedCredentials {
        SharedCredentials::new(self.exchange.clone(), self.role.subscribe())
    }

    /// `given` as the next process the worker starts has it.
    pub(crate) fn over(&self, given: Arc<Environment>) -> Arc<Environment> {
        if self.role.borrow().is_none() {
            return given;
        }
        let bare = INSTEAD_OF_THE_ROLE.into_iter().fold((*given).clone(), Environment::without);
        let with_files = bare.with(CONFIG_FILE, self.files.config()).with(CREDENTIALS_FILE, self.files.credentials());
        Arc::new(with_files.with(READS_CONFIG, "1").with(NO_MACHINE_ROLE, "true"))
    }

    /// Refused as `Internal` where the files can't be written. What the worker starts has no credentials after that,
    /// rather than the machine's login.
    pub(crate) async fn set(&self, role: Option<AwsRole>) -> Result<(), ApiError> {
        self.role.send_replace(role);
        let written = self.write_newest().await;
        written.map_err(|why| ApiError::new(ErrorCode::Internal, format!("couldn't set up AWS access: {why}")))
    }

    /// A set on the worker's last connection can still be writing as the next one's arrives. Whichever writes last
    /// writes the role that was set last.
    async fn write_newest(&self) -> io::Result<()> {
        let mut serving = self.serving.lock().await;
        // Files stay for processes that began with a role, whose next credentials the hub refuses with why.
        let Some(role) = self.role.borrow().clone() else { return Ok(()) };
        if serving.is_none() {
            let listener = Listener::bind().await?;
            let handle = listener.handle()?;
            let task = tokio::spawn(serve(listener, self.credentials())).abort_handle();
            *serving = Some(Serving { handle, task });
        }
        let Some(Serving { handle, .. }) = &*serving else { return Ok(()) };
        let (files, handle) = (self.files.clone(), handle.clone());
        let writing = tokio::task::spawn_blocking(move || files.write(&role.region, &handle));
        let written = writing.await.map_err(io::Error::other).flatten();
        if written.is_err() {
            // The last role's config can still be there, and tools would use this role in that one's region.
            *serving = None;
        }
        written
    }

    /// Called as the worker starts and as it exits, for what a killed one left.
    pub(crate) fn remove(&self) {
        self.role.send_replace(None);
        if let Err(error) = self.files.remove() {
            warn!(name: "aws.files_unremoved", %error, "Couldn't remove the files that give AWS's tools a role");
        }
    }
}
