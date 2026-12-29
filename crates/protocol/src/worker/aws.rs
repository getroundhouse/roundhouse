//! The AWS role a project's workspaces use: what the hub sets on their workers, and the tokens it signs for them.

use std::time::Duration;

use crate::client::ApiError;
use crate::model::{AwsRole, WorkloadToken};

/// What each process the worker starts after the answer uses AWS as. What's running with a project's role gets its next
/// credentials for the role last set, and none once the project has no role.
///
/// A worker that can't write its files answers `Unavailable`. What it starts then may have no AWS credentials, but
/// doesn't use the machine's.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AwsSet {
    /// `None` leaves it whatever AWS login the machine has.
    #[n(1)]
    pub role: Option<AwsRole>,
}

/// Signing is immediate. The rest is for reading the project and for a busy hub.
pub const SIGN_WITHIN: Duration = Duration::from_secs(10);

/// How a workspace proves to a service outside the hub which project it's in.
#[rrpc::service]
pub trait WorkloadIdentity {
    /// The hub names the workspace that the worker's connection is for. It's refused as `Unavailable`, saying why,
    /// unless its project is set up for AWS. Safe to send again.
    #[rpc(timeout = SIGN_WITHIN)]
    fn sign_for_aws() -> Query<Result<SignedForAws, ApiError>>;
}

/// AWS refuses the token for any other role.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedForAws {
    #[n(1)]
    pub token: WorkloadToken,
    #[n(2)]
    pub role: AwsRole,
}
