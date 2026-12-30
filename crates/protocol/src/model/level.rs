use serde::{Deserialize, Serialize};

use super::{ChatId, ProposalId, ReferenceAsk, TerminalId, WorkspaceId};

/// Which part of the hub a change belongs to.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[serde(tag = "level", rename_all = "snake_case")]
pub enum Level {
    Hub,
    Workspace {
        id: WorkspaceId,
    },
    /// A chat's log, its live output, the records of only that chat and what only its pane draws.
    #[serde(rename = "session")]
    Chat {
        id: ChatId,
    },
    /// What a terminal shows.
    Terminal {
        id: TerminalId,
    },
    /// An issue or a pull request, as a chip draws it.
    Reference {
        reference: ReferenceAsk,
    },
    /// The current title, chat and standing for one proposal, replaced in full on each change.
    Proposal {
        id: ProposalId,
    },
    #[serde(other)]
    Unknown,
}
