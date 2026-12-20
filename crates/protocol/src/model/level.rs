use serde::{Deserialize, Serialize};

use super::{ProposalId, ReferenceAsk, SessionId, TerminalId, WorkspaceId};

/// What a subscription follows: one of the levels `docs/principles/serving.md` names, and which thing at it. A client
/// can't narrow one by a condition.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[serde(tag = "level", rename_all = "snake_case")]
pub enum Level {
    /// Every record but those of one session, and the observations a sidebar draws for every workspace.
    Hub,
    /// What only a workspace's own pane draws.
    Workspace { id: WorkspaceId },
    /// A session's log, its live snapshot, the records of only that session and what only its pane draws.
    Session { id: SessionId },
    /// What a terminal shows.
    Terminal { id: TerminalId },
    /// An issue or a pull request, as a chip draws it.
    Reference { reference: ReferenceAsk },
    /// The current title, chat and standing for one proposal, replaced in full on each change.
    Proposal { id: ProposalId },
    #[serde(other)]
    Unknown,
}
