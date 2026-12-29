use super::machines::SaveResult;
use crate::client_to_hub::RPC_TIMEOUT;
use crate::model::{AwsRole, ProjectId, Rev};

#[rrpc::service]
pub trait Aws {
    /// Workspaces of the project that don't use their machine's AWS login use the role from their next credentials on.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn save_role(edit: SaveAwsRole) -> Command<SaveResult>;
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveAwsRole {
    #[n(1)]
    pub project: ProjectId,
    #[n(2)]
    pub expected: Rev,
    /// `None` turns AWS off for the project. Credentials its workspaces have already last up to an hour.
    #[n(3)]
    pub role: Option<AwsRole>,
}
