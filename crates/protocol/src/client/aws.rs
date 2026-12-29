use std::time::Duration;

use super::machines::SaveResult;
use crate::client_to_hub::RPC_TIMEOUT;
use crate::model::{AwsRole, ProjectId};

/// The hub waits 20 s for AWS.
const TEST_TIMEOUT: Duration = Duration::from_secs(30);

#[rrpc::service]
pub trait Aws {
    /// Workspaces of the project that don't use their machine's AWS login use the role from their next credentials on.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn save_role(edit: SaveAwsRole) -> Command<SaveResult>;

    /// Has the hub assume the project's saved role as its workspaces do.
    #[rpc(timeout = TEST_TIMEOUT)]
    fn test_role(project: ProjectId) -> Query<RoleTest>;
}

#[must_use]
#[rrpc::message(open)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoleTest {
    #[n(1)]
    Works,
    /// Why not, for a person.
    #[n(2)]
    Fails(#[n(1)] String),
    #[n(3)]
    Unknown,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveAwsRole {
    #[n(1)]
    pub project: ProjectId,
    /// The role the edit was based on. The save is refused as a `Conflict` if that isn't the project's role any more.
    #[n(2)]
    pub expected: Option<AwsRole>,
    /// `None` turns AWS off for the project. Credentials its workspaces have already last up to an hour.
    #[n(3)]
    pub role: Option<AwsRole>,
}
