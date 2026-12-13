use serde::{Deserialize, Serialize};

use crate::model::{ReferenceAsk, ReferenceRead, WorkspaceId};

/// The hub keeps what it found for every client, and reads one again only once what it has is a minute old, so a client
/// asks for those it shows as often as it likes, and two clients showing one chat ask GitHub once.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ReferencesRead {
    pub workspace: WorkspaceId,
    pub references: Vec<ReferenceAsk>,
}

/// In the order they were asked.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct References {
    pub references: Vec<ReferenceRead>,
}
