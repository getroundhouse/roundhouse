//! A link can name a chat in a workspace the reader has never opened.
use super::chat_lists::Work;
use crate::model::{AgentKind, ChatId, Title, WorkspaceId};

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reference {
    #[n(1)]
    Found(#[n(1)] ChatReference),
    #[n(2)]
    Missing(#[n(1)] ChatId),
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatReference {
    #[n(1)]
    pub id: ChatId,
    #[n(2)]
    pub workspace_id: WorkspaceId,
    #[n(3)]
    pub title: Option<Title>,
    #[n(4)]
    pub work: Work,
    #[n(5)]
    pub agent: AgentKind,
}

impl ChatReference {
    pub fn label(&self) -> &str {
        self.title.as_deref().unwrap_or("Untitled")
    }
}

impl Reference {
    pub fn id(&self) -> &ChatId {
        match self {
            Self::Found(chat) => &chat.id,
            Self::Missing(id) => id,
        }
    }
}

impl rrpc::Apply<Self> for Reference {
    fn apply(&mut self, next: Self, _: u64) -> rrpc::Result<()> {
        if next.id() != self.id() {
            return Err(rrpc::Error::Malformed);
        }
        *self = next;
        Ok(())
    }
}
