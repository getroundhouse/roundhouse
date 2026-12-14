use protocol::model::{AgentDescription, AgentKind};

use crate::{ClientError, Connection, Result};

/// Until the hub has described them, a view offers only what a chat already runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Agents {
    pub(super) described: Vec<AgentDescription>,
}

impl Agents {
    /// Reads the agents the hub describes, once a connection, since a hub says the same while it runs. Only losing the
    /// connection fails: a refusal, or an answer that can't be read, describes none.
    pub fn read(connection: &Connection) -> Result<Agents> {
        match connection.agent_list() {
            Ok(described) => Ok(Agents { described }),
            Err(ClientError::Api(_) | ClientError::Unexpected(_) | ClientError::NoKey(_)) => Ok(Agents::default()),
            Err(e @ (ClientError::Io(_) | ClientError::Disconnected)) => Err(e),
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn new(described: Vec<AgentDescription>) -> Agents {
        Agents { described }
    }

    pub fn described(&self) -> &[AgentDescription] {
        &self.described
    }

    pub fn named(&self) -> impl Iterator<Item = &AgentDescription> {
        self.described.iter().filter(|agent| agent.kind != AgentKind::Unknown)
    }

    pub fn with_logins(&self) -> impl Iterator<Item = &AgentDescription> {
        self.named().filter(|agent| agent.accepts_login())
    }

    /// `None` for a kind the hub doesn't describe, one this build can't name, and before the hub has said.
    pub fn of(&self, kind: AgentKind) -> Option<&AgentDescription> {
        let named = kind != AgentKind::Unknown;
        self.described.iter().find(|agent| named && agent.kind == kind)
    }

    /// The first the hub describes that this build can name, or Claude until it has said.
    pub fn for_new_chat(&self) -> AgentKind {
        self.new_chat().map_or(AgentKind::Claude, |agent| agent.kind)
    }

    pub fn new_chat(&self) -> Option<&AgentDescription> {
        self.named().next()
    }

    /// What a person picks from for a new chat or workspace: none while the hub names fewer than two, since there's
    /// nothing to pick.
    pub fn to_choose_from(&self) -> Vec<&AgentDescription> {
        let named: Vec<_> = self.named().collect();
        if named.len() < 2 { Vec::new() } else { named }
    }
}
