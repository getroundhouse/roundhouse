use std::sync::Arc;

use aws_sts::{ANSWERS_WITHIN, NotAssumed, Session, Sts};
use protocol::model::AwsRole;
use protocol::worker::aws::{SIGN_WITHIN, SignedForAws};
use serde_json::json;

use super::command;
use super::credentials::Credentials;
use crate::tools::HubCalls;

const _: () = assert!(SIGN_WITHIN.as_secs() + ANSWERS_WITHIN.as_secs() < command::WITHIN.as_secs());

/// Gets credentials for the project's role: a token from the hub, and then what AWS gives for it.
pub(super) struct Exchange {
    hub: Arc<HubCalls>,
    sts: Sts,
}

/// Each is told to whoever ran the tool, so none has a token in it.
#[derive(thiserror::Error, Debug)]
pub(super) enum NoCredentials {
    /// In the hub's words, as when the project has no role.
    #[error("{0}")]
    Refused(String),
    #[error("Roundhouse’s hub isn’t answering, so it can’t sign in to AWS. Try again.")]
    NoHub,
    #[error(transparent)]
    Aws(#[from] NotAssumed),
}

impl Exchange {
    pub(super) fn new(hub: Arc<HubCalls>, sts: Sts) -> Self {
        Self { hub, sts }
    }

    /// With the role they're for, which only the hub knows for certain.
    pub(super) async fn credentials(&self) -> Result<(AwsRole, Credentials), NoCredentials> {
        let signed = self.hub.sign_for_aws().await.map_err(|_| NoCredentials::NoHub)?;
        let SignedForAws { token, role } = signed.map_err(|refused| NoCredentials::Refused(refused.message))?;
        let session = self.sts.assume(&role, &token).await?;
        Ok((role, printed(&session)))
    }
}

/// The form of a credential command's answer, whose version is 1.
fn printed(session: &Session) -> Credentials {
    let printed = json!({
        "Version": 1,
        "AccessKeyId": session.access_key_id,
        "SecretAccessKey": session.secret_access_key,
        "SessionToken": session.session_token,
        "Expiration": session.expiration,
    });
    Credentials::new(printed.to_string())
}
