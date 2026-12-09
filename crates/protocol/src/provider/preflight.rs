use serde::{Deserialize, Serialize};

use super::{Command, ProviderRequest, Request};
use crate::model::{AgentKind, RepoOrigin};

/// Returns the command whose stdin and stdout carry the exchange in [`crate::preflight`].
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct OpenPreflight {
    pub project: RepoOrigin,
    pub agent: AgentKind,
}

impl Request for OpenPreflight {
    type Reply = Command;

    fn into_request(self) -> ProviderRequest {
        ProviderRequest::OpenPreflight(self)
    }
}
