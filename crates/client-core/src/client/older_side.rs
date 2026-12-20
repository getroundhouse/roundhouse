use protocol::client::{ApiError, CLIENT_PROTOCOL_VERSION, ErrorCode};

use super::ClientError;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OlderSide {
    /// `version` is `None` for a hub from before hubs said their release as they refused a hello.
    Hub { version: Option<String> },
    /// This client. The hub is of this release.
    Client { hub_version: String },
}

impl ClientError {
    /// A hub that doesn't say what it speaks is from before hubs did, so it's the older one.
    pub fn older_side(&self) -> Option<OlderSide> {
        let ClientError::Api(ApiError { code: ErrorCode::VersionMismatch, hub, .. }) = self else { return None };
        Some(match hub {
            Some(hub) if hub.speaks.oldest > CLIENT_PROTOCOL_VERSION => {
                OlderSide::Client { hub_version: hub.version.clone() }
            }
            Some(hub) => OlderSide::Hub { version: Some(hub.version.clone()) },
            None => OlderSide::Hub { version: None },
        })
    }
}
