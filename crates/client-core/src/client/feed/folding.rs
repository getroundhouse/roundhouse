use parking_lot::Mutex;
use protocol::client::ClientResponse;
use protocol::client::account_sign_ins::AccountSignInEnded;
use protocol::client::agent::PromptSent;
use protocol::client::tool_server_saves::ToolServerSaved;
use protocol::model::Record;

use super::super::follow::{Following, Reach};
use crate::records::HubRecords;

#[derive(Default)]
pub(in super::super) struct Folding {
    into: Mutex<Vec<Reach<HubRecords>>>,
}

impl Folding {
    pub(super) fn reach(&self, records: &Following<HubRecords>) {
        let mut into = self.into.lock();
        if !into.iter().any(|reach| reach.reaches(records)) {
            into.push(records.reach());
        }
    }

    /// A copy keeps whichever of the reply and what the feed tells of is newer, so it doesn't matter which comes first.
    pub(in super::super) fn fold(&self, response: &ClientResponse) {
        let carried = carried(response);
        if carried.is_empty() {
            return;
        }
        self.into.lock().retain(|reach| {
            reach.change(|records| {
                let mut changed = false;
                for record in &carried {
                    changed |= records.apply_record(record.clone());
                }
                changed
            })
        });
    }
}

/// A list carries none. A reply to a list has no revision, so one read on another thread could put an older copy in
/// place of a newer.
#[expect(clippy::too_many_lines, reason = "a flat match over every reply, so a new one has to have an arm")]
fn carried(response: &ClientResponse) -> Vec<Record> {
    match response {
        ClientResponse::HubSettings(settings) => vec![Record::HubSettings(settings.clone())],
        ClientResponse::NewWorkspaceDraft(draft) => vec![Record::NewWorkspaceDraft(draft.clone())],
        ClientResponse::NewWorkspaceMade(made) => {
            vec![Record::Workspace(made.workspace.clone()), Record::Session(made.session.clone())]
        }
        ClientResponse::Repo(project) => vec![Record::Project(project.clone())],
        ClientResponse::ModelList(list) => vec![Record::ModelList(list.clone())],
        ClientResponse::Workspace(workspace) => vec![Record::Workspace(workspace.clone())],
        ClientResponse::Comment(comment) => vec![Record::Comment(comment.clone())],
        ClientResponse::Session(session) => vec![Record::Session(session.clone())],
        ClientResponse::PromptSent(PromptSent::Queued { session }) => vec![Record::Session((**session).clone())],
        ClientResponse::Account(account) | ClientResponse::AccountSignInEnded(AccountSignInEnded::Connected { account }) => vec![Record::Account(account.clone())],
        ClientResponse::GithubAccount(account) => vec![Record::GithubAccount(account.clone())],
        ClientResponse::GithubSignIn(sign_in) => vec![Record::GithubSignIn(sign_in.clone())],
        ClientResponse::GithubApp(app) => vec![Record::GithubApp(app.clone())],
        ClientResponse::ToolServer(server)
        | ClientResponse::ToolServerSaved(ToolServerSaved::Saved { server }) => vec![Record::ToolServer(server.clone())],
        ClientResponse::Terminal(terminal) => vec![Record::Terminal(terminal.clone())],
        ClientResponse::Proposal(proposal) => vec![Record::Proposal(proposal.clone())],
        ClientResponse::Repos(_)
        | ClientResponse::GithubRepositories(_)
        | ClientResponse::Workspaces(_)
        | ClientResponse::Comments(_)
        | ClientResponse::Sessions(_)
        // And what isn't a record.
        | ClientResponse::Subscribed(_)
        | ClientResponse::TerminalRows(_)
        | ClientResponse::TerminalBounds(_)
        | ClientResponse::TerminalText(_)
        | ClientResponse::TerminalFit(_)
        | ClientResponse::Devices(_)
        | ClientResponse::Pairing(_)
        | ClientResponse::Device(_)
        | ClientResponse::Hello(_)
        | ClientResponse::GhLogin(_)
        | ClientResponse::MachineLogins(_)
        | ClientResponse::Ok
        | ClientResponse::HubStatus(_)
        | ClientResponse::ProjectFolder(_) | ClientResponse::ProjectAddition(_) | ClientResponse::Agents(_)
        | ClientResponse::GitStatus(_)
        | ClientResponse::GitDiff(_)
        | ClientResponse::FileDiff(_)
        | ClientResponse::SetupLog(_)
        | ClientResponse::PullRequest(_)
        | ClientResponse::References(_)
        | ClientResponse::Events(_)
        | ClientResponse::PlacedEvents(_)
        | ClientResponse::Prompts(_)
        | ClientResponse::Compactions(_)
        | ClientResponse::Found(_)
        | ClientResponse::PromptRecorded(_)
        | ClientResponse::PromptSent(PromptSent::Recorded { .. } | PromptSent::Unknown)
        | ClientResponse::Attachment(_)
        | ClientResponse::AttachmentData(_)
        | ClientResponse::GithubAppManifest(_)
        | ClientResponse::ToolServerChecked(_)
        | ClientResponse::ToolServerSaved(
            ToolServerSaved::NotListed { .. } | ToolServerSaved::Cancelled | ToolServerSaved::Unknown,
        )
        | ClientResponse::AccountSignInBegun(_)
        | ClientResponse::AccountSignInEnded(AccountSignInEnded::Declined | AccountSignInEnded::Unknown)
        | ClientResponse::ToolSignInBegun(_)
        | ClientResponse::WorktreeFiles(_)
        | ClientResponse::FileContents(_)
        | ClientResponse::FileOpened(_)
        | ClientResponse::FilePages(_)
        | ClientResponse::FileRange(_)
        | ClientResponse::FilePatched(_)
        // A proposal's revisions, but for its newest, which only the proposal carries.
        | ClientResponse::ProposalRevisions(_) => Vec::new(),
    }
}
