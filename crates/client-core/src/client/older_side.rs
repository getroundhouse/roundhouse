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

#[cfg(test)]
mod tests {
    use protocol::client::HubRefusing;
    use protocol::versions::Versions;

    use super::*;

    /// A hub that refused this client is the older side unless the oldest it speaks is newer than this client, and one too
    /// old to say what it speaks, or its release, is older.
    #[spec_link::spec(
        "hubs/connecting.md",
        "across-a-protocol-break-with-a-paired-hub-the-app-says-whether-the-hub-or-the-app-needs-updating"
    )]
    #[test]
    fn the_older_side_is_the_one_whose_versions_the_other_has_moved_past() {
        let refused_by = |speaks: Option<Versions>| -> ClientError {
            match speaks {
                Some(speaks) => ApiError::versions_differ("refused", HubRefusing { version: "0.1.9".into(), speaks }),
                None => ApiError::new(ErrorCode::VersionMismatch, "refused"),
            }
            .into()
        };
        let newer = Versions { oldest: CLIENT_PROTOCOL_VERSION + 1, newest: CLIENT_PROTOCOL_VERSION + 2 };
        let older = Versions::only(CLIENT_PROTOCOL_VERSION - 1);

        let sides =
            [refused_by(Some(newer)), refused_by(Some(older)), refused_by(None)].map(|error| error.older_side());

        assert_eq!(
            sides,
            [
                Some(OlderSide::Client { hub_version: "0.1.9".into() }),
                Some(OlderSide::Hub { version: Some("0.1.9".into()) }),
                Some(OlderSide::Hub { version: None }),
            ]
        );
        assert_eq!(ClientError::Disconnected.older_side(), None, "only a refusal across a break has a side");
    }
}
