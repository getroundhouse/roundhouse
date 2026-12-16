use super::HubNotice;
use crate::model::{Level, RecordKey};

impl HubNotice {
    /// `None` for what's sent at no level: `Resync`, since a subscription that falls behind is sent where it stands
    /// again, `Unknown`, and the removal of a proposal, which names no session, and which the hub never sends.
    pub fn level(&self) -> Option<Level> {
        let session = |id: &crate::model::SessionId| Some(Level::Session { id: id.clone() });
        match self {
            HubNotice::Subagent(subagent) => session(&subagent.session_id),
            HubNotice::Proposal(proposal) => session(&proposal.session_id),
            HubNotice::OpenQuestion(q) => session(&q.session_id),
            HubNotice::ReplyHeard(heard) => session(&heard.session_id),
            HubNotice::Removed { record, .. } => match record {
                RecordKey::OpenQuestion { session_id, .. }
                | RecordKey::Subagent { session_id, .. }
                | RecordKey::ReplyHeard { session_id, .. } => session(session_id),
                RecordKey::Proposal { .. } | RecordKey::Unknown => None,
                RecordKey::Project { .. }
                | RecordKey::Repository { .. }
                | RecordKey::Workspace { .. }
                | RecordKey::Session { .. }
                | RecordKey::Comment { .. }
                | RecordKey::HubSettings
                | RecordKey::NewWorkspaceDraft
                | RecordKey::Account { .. }
                | RecordKey::GithubAccount { .. }
                | RecordKey::GithubSignIn { .. }
                | RecordKey::GithubApp { .. }
                | RecordKey::ToolServer { .. }
                | RecordKey::Terminal { .. }
                | RecordKey::Provider { .. }
                | RecordKey::ModelList(_)
                | RecordKey::HubUpdate => Some(Level::Hub),
            },
            HubNotice::Observation(observation) => observation.key().level(),
            HubNotice::ObservationRemoved { observation, .. } => observation.level(),
            HubNotice::Project(_)
            | HubNotice::Repository(_)
            | HubNotice::Workspace(_)
            | HubNotice::Session(_)
            | HubNotice::Comment(_)
            | HubNotice::HubSettings(_)
            | HubNotice::Account(_)
            | HubNotice::NewWorkspaceDraft(_)
            | HubNotice::GithubAccount(_)
            | HubNotice::GithubSignIn(_)
            | HubNotice::GithubApp(_)
            | HubNotice::ToolServer(_)
            | HubNotice::Terminal(_)
            | HubNotice::Provider(_)
            | HubNotice::ModelList(_)
            | HubNotice::HubUpdate(_) => Some(Level::Hub),
            HubNotice::Resync | HubNotice::Unknown => None,
        }
    }
}
