use std::collections::BTreeMap;

use crate::model::{ChatId, Rev, Title, WorkspaceId};

/// Current occurrences eligible for a desktop notification, ordered by chat ID.
#[rrpc::message]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatNeeds {
    #[n(1)]
    pub through: Rev,
    #[n(2)]
    pub chats: BTreeMap<ChatId, ChatNeed>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatNeed {
    #[n(1)]
    pub workspace: WorkspaceId,
    #[n(2)]
    #[cbor(decode_with = "Title::decode_optional")]
    pub title: Option<Title>,
    /// The revision of the reply. Marking an old reply unread never sets this.
    #[n(3)]
    pub unread_since: Option<Rev>,
    #[n(4)]
    pub waiting_since: Option<Rev>,
    #[n(5)]
    pub stopped_since: Option<Rev>,
    /// The workspace list may arrive after the first reply in a new workspace.
    #[n(6)]
    pub workspace_label: String,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NeedsChange {
    #[n(1)]
    pub through: Rev,
    #[n(2)]
    pub put: BTreeMap<ChatId, ChatNeed>,
    #[n(3)]
    pub remove: Vec<ChatId>,
}

impl ChatNeeds {
    pub fn changes(&self, next: &Self) -> Option<NeedsChange> {
        let put: BTreeMap<_, _> = next
            .chats
            .iter()
            .filter(|(id, need)| self.chats.get(*id) != Some(*need))
            .map(|(id, need)| (id.clone(), need.clone()))
            .collect();
        let remove: Vec<_> = self.chats.keys().filter(|id| !next.chats.contains_key(*id)).cloned().collect();
        (!put.is_empty() || !remove.is_empty()).then_some(NeedsChange { through: next.through, put, remove })
    }
}

impl rrpc::Apply<NeedsChange> for ChatNeeds {
    fn apply(&mut self, change: NeedsChange, _: u64) -> rrpc::Result<()> {
        if change.through <= self.through {
            return Err(rrpc::Error::Malformed);
        }
        self.through = change.through;
        for id in change.remove {
            self.chats.remove(&id);
        }
        self.chats.extend(change.put);
        Ok(())
    }
}
