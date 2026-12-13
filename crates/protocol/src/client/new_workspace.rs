use serde::{Deserialize, Serialize};

use super::{ApiError, ClientResponse, Reply};
use crate::model::{ClientRequestId, NewWorkspaceDraftToKeep, Session, Workspace};

/// Makes a workspace and its chat from the dialog as the hub keeps it, so a client doesn't send its files again. A file
/// `made_of` names that the hub doesn't keep is refused before anything is made. The hub keeps the dialog until the
/// chat has the prompt, then empties it if it still says what `made_of` does. A prompt the chat can't be sent goes to
/// its composer if every file it carries can be copied there, and otherwise stays in the dialog.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct NewWorkspaceCreate {
    pub made_of: NewWorkspaceDraftToKeep,
    pub client_request_id: ClientRequestId,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct NewWorkspaceMade {
    pub workspace: Workspace,
    pub session: Session,
    /// Why the chat couldn't be given the model, effort and mode picked. Its prompt isn't sent then, so a chat that's
    /// to plan doesn't start on it with full access.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unchosen: Option<ApiError>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsent: Option<UnsentPrompt>,
}

impl Reply for NewWorkspaceMade {
    fn records(&self) -> Vec<crate::model::Record> {
        use crate::model::Record;
        vec![Record::Workspace(self.workspace.clone()), Record::Session(self.session.clone())]
    }

    fn tagged(self) -> ClientResponse {
        ClientResponse::NewWorkspaceMade(Box::new(self))
    }

    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::NewWorkspaceMade(made) = response else { return Err(response) };
        Ok(*made)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct UnsentPrompt {
    pub error: ApiError,
    /// Whether the prompt is in the chat's composer, with every file it carries. Otherwise it's only in the dialog,
    /// which the hub goes on keeping.
    pub in_composer: bool,
}
