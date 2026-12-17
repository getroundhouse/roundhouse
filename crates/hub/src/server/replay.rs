//! What a request sent again is answered with, from what its operation saved the first time.

use protocol::client::{ApiError, ClientRequest, ClientResponse, agent, records};

use crate::hub::Hub;

pub(super) async fn replay(
    hub: &Hub,
    saved: crate::store::operations::Saved,
    request: &ClientRequest,
) -> Result<ClientResponse, ApiError> {
    use crate::store::operations::Saved;
    Ok(match saved {
        Saved::Comment(id) => ClientResponse::Comment(hub.blocking(move |store| store.get_comment(&id)).await?),
        Saved::Question(question) => {
            let ClientRequest::ChatQuestionDraft(draft) = request else { return Ok(ClientResponse::Ok) };
            let id = draft.change.id.clone();
            ClientResponse::OpenQuestion(hub.blocking(move |store| store.open_question(&id, &question)).await?)
        }
        Saved::Deleted => ClientResponse::Ok,
        Saved::Sent(_) | Saved::Queued(_) if matches!(request, ClientRequest::SessionCompact(_)) => ClientResponse::Ok,
        Saved::Sent(seq) if matches!(request, ClientRequest::SessionPrompt(_)) => {
            ClientResponse::PromptRecorded(agent::PromptRecorded { seq, duplicate: true })
        }
        Saved::Sent(seq) => ClientResponse::PromptSent(agent::PromptSent::Recorded { seq, duplicate: true }),
        Saved::Queued(id) if matches!(request, ClientRequest::SessionSend(_)) => {
            ClientResponse::PromptSent(agent::PromptSent::Queued { session: Box::new(hub.session_get(id).await?) })
        }
        Saved::Prepared(progress) => ClientResponse::ProjectAddition(progress),
        Saved::Added(id) => {
            let ClientRequest::ProjectAdd(plan) = request else {
                return Err(crate::error::internal("the operation belonged to another request"));
            };
            ClientResponse::ProjectAddition(records::ProjectAddition {
                steps: vec![records::RepositoryStep::Ready; plan.repositories.len()],
                prepared: vec![],
                added: Some(id),
            })
        }
        Saved::Project(id) => ClientResponse::Repo(hub.blocking(move |store| store.get_project(&id)).await?),
        Saved::Workspace(id) => ClientResponse::Workspace(hub.workspace(&id).await?),
        Saved::Queued(id) | Saved::Session(id) => ClientResponse::Session(hub.session_get(id).await?),
        Saved::Draft => {
            ClientResponse::NewWorkspaceDraft(hub.blocking(crate::store::Store::new_workspace_draft).await?)
        }
        Saved::Proposal(id) => ClientResponse::Proposal(hub.blocking(move |store| store.get_proposal(&id)).await?),
        Saved::Unconfirmed(pending) => {
            return Err(ApiError::new(protocol::client::ErrorCode::Worker, pending.message()));
        }
        Saved::Switch(_) => return Err(crate::error::internal("a switch receipt outside the switch service")),
        Saved::Title(_) => return Err(crate::error::internal("a title receipt outside the title service")),
        Saved::Rename(_) => return Err(crate::error::internal("a project rename outside the project service")),
        Saved::ArchiveAfterTurn(_)
        | Saved::NeedsForce(_)
        | Saved::Follow(_)
        | Saved::FollowedChat(..)
        | Saved::FollowedMessage(..)
        | Saved::Message(_) => {
            return Err(crate::error::internal("a worker operation on the client link"));
        }
    })
}
