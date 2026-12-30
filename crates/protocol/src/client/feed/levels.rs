use super::HubNotice;
use crate::model::{Level, RecordKey};

impl HubNotice {
    /// A removal that lacks its parent ID has no level.
    pub fn level(&self) -> Option<Level> {
        let chat = |id: &crate::model::ChatId| Some(Level::Chat { id: id.clone() });
        match self {
            HubNotice::Workspace(workspace) => Some(Level::Workspace { id: workspace.id.clone() }),
            HubNotice::Comment(comment) => Some(Level::Workspace { id: comment.workspace_id.clone() }),
            HubNotice::Terminal(terminal) => Some(Level::Workspace { id: terminal.workspace_id.clone() }),
            HubNotice::Subagent(subagent) => chat(&subagent.chat_id),
            HubNotice::Proposal(proposal) => chat(&proposal.chat_id),
            HubNotice::OpenQuestion(q) => chat(&q.chat_id),
            HubNotice::ReplyHeard(heard) => chat(&heard.chat_id),
            HubNotice::Removed { record, .. } => match record {
                RecordKey::OpenQuestion { chat_id, .. }
                | RecordKey::Subagent { chat_id, .. }
                | RecordKey::ReplyHeard { chat_id, .. } => chat(chat_id),
                RecordKey::Workspace { id } => Some(Level::Workspace { id: id.clone() }),
                RecordKey::Comment { .. }
                | RecordKey::Terminal { .. }
                | RecordKey::Proposal { .. }
                | RecordKey::Unknown => None,
                RecordKey::Project { .. }
                | RecordKey::Repository { .. }
                | RecordKey::HubSettings
                | RecordKey::NewWorkspaceDraft
                | RecordKey::Account { .. }
                | RecordKey::GithubAccount { .. }
                | RecordKey::GithubSignIn { .. }
                | RecordKey::GithubApp { .. }
                | RecordKey::ToolServer { .. }
                | RecordKey::Provider { .. }
                | RecordKey::ModelList(_) => Some(Level::Hub),
            },
            HubNotice::Observation(observation) => observation.key().level(),
            HubNotice::ObservationRemoved { observation, .. } => observation.level(),
            HubNotice::Project(_)
            | HubNotice::Repository(_)
            | HubNotice::HubSettings(_)
            | HubNotice::Account(_)
            | HubNotice::NewWorkspaceDraft(_)
            | HubNotice::GithubAccount(_)
            | HubNotice::GithubSignIn(_)
            | HubNotice::GithubApp(_)
            | HubNotice::ToolServer(_)
            | HubNotice::Provider(_)
            | HubNotice::ModelList(_) => Some(Level::Hub),
            HubNotice::Resync | HubNotice::Unknown => None,
        }
    }
}
