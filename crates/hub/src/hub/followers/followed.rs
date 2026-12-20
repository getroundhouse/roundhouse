use protocol::model::{Level, ProposalId, ReferenceAsk, SessionId, TerminalId, WorkspaceId};

/// A `protocol::model::Level` the hub knows, so nothing followed is from a newer client.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Followed {
    Hub,
    Workspace(WorkspaceId),
    Session(SessionId),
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
            Level::Session { id } => Followed::Session(id.clone()),
            Level::Terminal { id } => Followed::Terminal(id.clone()),
            Level::Reference { reference } => Followed::Reference(reference.clone()),
            Level::Proposal { id } => Followed::Proposal(id.clone()),
            Level::Unknown => return Err(()),
        })
    }
}
