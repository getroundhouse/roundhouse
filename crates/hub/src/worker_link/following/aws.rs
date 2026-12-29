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

    fn refused(&mut self, link: &WorkerLink, refused: ApiError) -> Result<(), ApiError> {
        // It uses its machine's login, which is right only while the project has no role.
        let too_old = refused.code == ErrorCode::Unsupported;
        if too_old && self.role().is_none() {
            return Ok(());
        }
        // After anything else, it could still be using the last role.
        if refused.code != ErrorCode::Internal {
            return Err(refused);
        }
        warn!(
            name: "worker.aws_unapplied",
            link = %link,
            error = refused.message,
            "A worker couldn't write the files for its project's AWS role, so what it starts may have no AWS credentials"
        );
        Ok(())
    }
}
