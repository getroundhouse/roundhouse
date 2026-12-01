use crate::{ClientError, Connection, Result};
use protocol::model::{AgentDescription, AgentKind};

/// Until the hub has described them, a view offers only what a chat already runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Agents {
    pub(super) described: Vec<AgentDescription>,
}

impl Agents {
    /// Once a connection, since a hub says the same while it runs. Only losing the connection fails: a refusal, or an
    /// answer that can't be read, describes none.
    pub fn read(connection: &Connection) -> Result<Agents> {
        match connection.agent_list() {
            Ok(described) => Ok(Agents { described }),
            Err(ClientError::Api(_) | ClientError::Unexpected(_) | ClientError::NoKey(_)) => Ok(Agents::default()),
            Err(
                e @ (ClientError::Io(_)
                | ClientError::Disconnected
                | ClientError::FingerprintMismatch { .. }
                | ClientError::Unreachable { .. }),
            ) => Err(e),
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
        self.named().filter(|agent| agent.login.is_some())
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
}
