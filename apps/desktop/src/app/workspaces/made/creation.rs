use client_core::ClientError;
use protocol::client::ApiError;
use protocol::client::chat_lists::WorkspaceRow;
use protocol::client::new_workspace::{NewWorkspaceMade, UnsentPrompt};
use protocol::model::{ChatId, SectionId};

use crate::new_workspace::Request;

pub(in super::super) struct Made {
    pub(in super::super) created: Option<(WorkspaceRow, ChatId)>,
    pub(in super::super) section: Option<SectionId>,
    pub(in super::super) prompt_saved: bool,
    /// If a step failed before it was sent.
    pub(in super::super) unsent: Option<Unsent>,
}

pub(in super::super) struct Unsent {
    /// The original request goes back to New workspace unless the hub put the prompt in the new chat.
    pub(in super::super) given_back: Option<Request>,
    pub(in super::super) failed: Step,
    pub(in super::super) error: ClientError,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super) enum Step {
    Workspace,
    /// The prompt isn't sent without them, so a chat that's to plan doesn't start on it with full access.
    Model,
    Prompt,
}

impl Step {
    pub(in super::super) fn failed(self, e: &ClientError) -> String {
        match self {
            Step::Workspace => client_core::refusals::couldnt("create the workspace", e),
            Step::Model => client_core::refusals::couldnt("give the chat the model, effort and mode chosen", e),
            Step::Prompt => client_core::refusals::couldnt("send that", e),
        }
    }
}

pub(in super::super) fn taken(request: Request, made: Result<NewWorkspaceMade, ClientError>) -> Made {
    match made {
        Ok(NewWorkspaceMade { workspace, first_chat, unchosen, unsent }) => {
            let section = request.creation.section.clone();
            let draft = &request.creation.made_of;
            let submitted = protocol::prompt::says_or_carries(&draft.text, draft.files.len());
            let unsent = unsent_by_the_hub(request, unchosen, unsent);
            Made {
                created: Some((WorkspaceRow::from(&workspace), first_chat)),
                section,
                prompt_saved: submitted && unsent.is_none(),
                unsent,
            }
        }
        Err(error) => {
            let unsent = Some(Unsent { given_back: Some(request), failed: Step::Workspace, error });
            Made { created: None, section: None, prompt_saved: false, unsent }
        }
    }
}

/// One the hub couldn't give the chat whole is still in New workspace, which is where it goes back.
fn unsent_by_the_hub(request: Request, unchosen: Option<ApiError>, unsent: Option<UnsentPrompt>) -> Option<Unsent> {
    let keep_at_source = unsent.as_ref().is_some_and(|prompt| !prompt.in_composer);
    let (failed, error) = match unchosen {
        Some(error) => (Step::Model, error),
        None => (Step::Prompt, unsent?.error),
    };
    Some(Unsent { given_back: keep_at_source.then_some(request), failed, error: error.into() })
}
