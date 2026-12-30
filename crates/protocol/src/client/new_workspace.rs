use serde::{Deserialize, Serialize};

use super::{ApiError, ClientResponse, Reply};
use crate::model::{ChatId, ClientRequestId, NewWorkspaceDraftToKeep, Workspace, WorkspaceId};

/// Makes a workspace and its chat from the dialog as the hub keeps it, so a client doesn't send its files again. A file
/// `made_of` names that the hub doesn't keep is refused before anything is made. The hub keeps the dialog until the
/// chat has the prompt, then empties it if it still says what `made_of` does. A prompt the chat can't be sent goes to
/// its composer if every file it carries can be copied there, and otherwise stays in the dialog.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct NewWorkspaceCreate {
    #[n(1)]
    pub made_of: NewWorkspaceDraftToKeep,
    #[n(2)]
    pub client_request_id: ClientRequestId,
    /// Chosen by the section's plus. It belongs to this creation, not the shared draft.
    #[n(3)]
    pub section: Option<crate::model::SectionId>,
    /// The client chooses a fresh UUID before sending. A retry keeps both IDs. Changing either is a conflict.
    #[n(4)]
    pub workspace_id: WorkspaceId,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct NewWorkspaceMade {
    #[n(1)]
    pub workspace: Workspace,
    /// The chat the hub made or chose for this request, even when the prompt stayed in the dialog.
    #[n(5)]
    pub first_chat: ChatId,
    /// Why the chat couldn't be given the model, effort and mode picked. Its prompt isn't sent then, so a chat that's
    /// to plan doesn't start on it with full access.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(3)]
    pub unchosen: Option<ApiError>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(4)]
    pub unsent: Option<UnsentPrompt>,
}

impl Reply for NewWorkspaceMade {
    fn tagged(self) -> ClientResponse {
        ClientResponse::NewWorkspaceMade(Box::new(self))
    }

    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::NewWorkspaceMade(made) = response else { return Err(response) };
        Ok(*made)
    }
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct UnsentPrompt {
    #[n(1)]
    pub error: ApiError,
    /// Whether the prompt is in the chat's composer, with every file it carries. Otherwise it's only in the dialog,
    /// which the hub goes on keeping.
    #[n(2)]
    pub in_composer: bool,
}
