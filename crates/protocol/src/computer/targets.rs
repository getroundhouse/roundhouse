use serde::{Deserialize, Serialize};

use crate::model::{DeviceId, RunId, SessionId};

crate::model::ids!(
    /// Made when a person lets a hub use this computer. Turning access off and on makes another, which none of the
    /// earlier permissions name.
    #[rrpc::message(transparent)]
    AccessId,
    /// A path on the target, resolved there.
    #[rrpc::message(transparent)]
    AbsolutePath,
);

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct ClientTarget {
    #[n(1)]
    pub device: DeviceId,
    #[n(2)]
    pub access: AccessId,
}

/// What a client lets this hub ask of it. It lasts as long as the connection that made it.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    #[n(1)]
    pub access: AccessId,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandContext {
    #[n(1)]
    pub target: ClientTarget,
    #[n(2)]
    pub chat: SessionId,
    #[n(3)]
    pub run: RunId,
}
