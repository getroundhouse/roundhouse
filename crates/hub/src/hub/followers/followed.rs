use protocol::model::{ChatId, Level, ProposalId, ReferenceAsk, TerminalId, WorkspaceId};

/// A subject a subscription keeps current.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Followed {
    Hub,
    Directory,
    Workspace(WorkspaceId),
    Chat(ChatId),
    Terminal(TerminalId),
    Reference(ReferenceAsk),
    Proposal(ProposalId),
}

impl TryFrom<&Level> for Followed {
    type Error = ();

    fn try_from(level: &Level) -> Result<Self, ()> {
        Ok(match level {
            Level::Hub => Followed::Hub,
            Level::Workspace { id } => Followed::Workspace(id.clone()),
            Level::Chat { id } => Followed::Chat(id.clone()),
            Level::Terminal { id } => Followed::Terminal(id.clone()),
            Level::Reference { reference } => Followed::Reference(reference.clone()),
            Level::Proposal { id } => Followed::Proposal(id.clone()),
            Level::Unknown => return Err(()),
        })
    }
}
