use protocol::client::{ApiError, ErrorCode};
use protocol::worker::AwsSet;
use tracing::warn;

use super::super::WorkerLink;
use super::Followed;
use crate::hub::ProjectsAwsRole;

impl Followed for ProjectsAwsRole {
    type Set = AwsSet;

    const CALLED: &'static str = "AWS role";

    fn set(&mut self) -> AwsSet {
        AwsSet { role: self.role().cloned() }
    }

    fn applied(&mut self, _: &WorkerLink) {}

    async fn changed(&mut self) -> bool {
        self.until_changed().await
    }

    /// One that couldn't write its files is used on, since all it lacks is credentials, and so is one too old to know
    /// of roles. Anything else leaves nothing to say it heard, and it could go on with the last role.
    fn refused(&mut self, link: &WorkerLink, refused: ApiError) -> Result<(), ApiError> {
        if !matches!(refused.code, ErrorCode::Internal | ErrorCode::Unsupported) {
            return Err(refused);
        }
        if self.role().is_some() {
            warn!(
                name: "worker.aws_unapplied",
                link = %link,
                error = refused.message,
                "A worker couldn't apply its project's AWS role, so what it starts may have no AWS credentials"
            );
        }
        Ok(())
    }
}
