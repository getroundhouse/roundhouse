use client_core::ClientError;
use protocol::capability::approvals::ApprovalMode;
use protocol::client::ApiError;
use protocol::client::new_workspace::{NewWorkspaceMade, UnsentPrompt};
use protocol::model::{Session, Workspace};

use crate::new_workspace::Request;

pub(in super::super) struct Made {
    pub(in super::super) workspace: Option<Workspace>,
    pub(in super::super) session: Option<Session>,
    /// If a step failed before it was sent.
    pub(in super::super) unsent: Option<Unsent>,
}

pub(in super::super) struct Unsent {
    /// The original request goes back to the dialog unless the hub put the prompt in the new chat.
    pub(in super::super) given_back: Option<Request>,
    pub(in super::super) mode: Option<ApprovalMode>,
    pub(in super::super) failed: Step,
    pub(in super::super) error: ClientError,
}

impl Unsent {
    pub(super) fn of(request: Request, failed: Step, error: ClientError) -> Self {
        Self { mode: request.made_of.mode, given_back: Some(request), failed, error }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super) enum Step {
    Workspace,
    /// The prompt isn't sent without them, so a chat that's to plan doesn't start on it with full access.
    Model,
    Prompt,
    /// The hub may have made it.
    Answer,
}

impl Step {
    pub(in super::super) fn failed(self, e: &ClientError) -> String {
        match self {
            Step::Workspace => client_core::refusals::couldnt("create the workspace", e),
            Step::Model => client_core::refusals::couldnt("give the chat the model, effort and mode chosen", e),
            Step::Prompt => client_core::refusals::couldnt("send that", e),
            Step::Answer => client_core::refusals::couldnt("tell whether the workspace was made", e),
        }
    }
}

pub(in super::super) fn taken(request: Request, made: Result<NewWorkspaceMade, ClientError>) -> Made {
    match made {
        Ok(NewWorkspaceMade { workspace, session, unchosen, unsent }) => {
            let unsent = unsent_by_the_hub(request, unchosen, unsent);
            Made { workspace: Some(workspace), session: Some(session), unsent }
        }
        Err(error) => {
            // A refusal comes before anything is made. Anything else, such as the connection going, may have come
            // after.
            let failed = if matches!(error, ClientError::Api(_)) { Step::Workspace } else { Step::Answer };
            let unsent = Some(Unsent::of(request, failed, error));
            Made { workspace: None, session: None, unsent }
        }
    }
}

/// One the hub couldn't give the chat whole is still in the dialog, which is where it goes back.
fn unsent_by_the_hub(request: Request, unchosen: Option<ApiError>, unsent: Option<UnsentPrompt>) -> Option<Unsent> {
    let failed = if unchosen.is_some() { Step::Model } else { Step::Prompt };
    let mode = request.made_of.mode;
    match (unsent, unchosen) {
        (Some(UnsentPrompt { error, in_composer: false }), unchosen) => {
            Some(Unsent::of(request, failed, ClientError::Api(unchosen.unwrap_or(error))))
        }
        (Some(UnsentPrompt { error, in_composer: true }), unchosen) => {
            let error = ClientError::Api(unchosen.unwrap_or(error));
            Some(Unsent { given_back: None, mode, failed, error })
        }
        // Nothing was typed, so there's nothing to give back, but the chat still isn't as chosen.
        (None, Some(unchosen)) => Some(Unsent { given_back: None, mode, failed, error: ClientError::Api(unchosen) }),
        (None, None) => None,
    }
}
