use std::collections::HashSet;

use protocol::client::chat_lists::{ChatNeed, ChatNeeds};
use protocol::model::{ChatId, Rev, Title};

/// The Mac bundle's identifier, which Windows takes as the app's ID too. A Mac reads it from the bundle.
pub(crate) const APP_ID: &str = "dev.getroundhouse.desktop";

/// The most pressing first, which is the one said when a chat comes to several at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Why {
    WaitingOnYou,
    StoppedShort,
    Finished,
}

impl Why {
    pub(crate) fn said(self) -> &'static str {
        match self {
            Why::WaitingOnYou => "Waiting on you",
            Why::StoppedShort => "Stopped short",
            Why::Finished => "Finished",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Came {
    pub(crate) chat: ChatId,
    pub(crate) workspace_label: String,
    pub(crate) title: Option<Title>,
    pub(crate) why: Why,
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Changes {
    pub(crate) came: Vec<Came>,
    /// Told of before, and no longer needing the person: read, answered, going again, closed, gone, or being read.
    pub(crate) went: Vec<ChatId>,
}

/// A device keeps its place across reconnects. A new run starts quietly, including chats the OS may
/// still have a banner for from a previous run.
#[derive(Debug, Default)]
pub(crate) struct Watch {
    through: Option<Rev>,
    told: HashSet<ChatId>,
}

impl Watch {
    pub(crate) fn look(&mut self, needs: &ChatNeeds, reading: Option<&ChatId>) -> Changes {
        if self.through == Some(needs.through) {
            let went = reading.filter(|id| self.told.remove(*id)).cloned().into_iter().collect();
            return Changes { went, ..Changes::default() };
        }
        let before = self.through.replace(needs.through).filter(|rev| *rev <= needs.through);
        let mut changes = Changes::default();
        let mut still = HashSet::new();
        for (id, need) in &needs.chats {
            let known = self.told.remove(id) || before.is_none();
            if Some(id) == reading {
                if known {
                    changes.went.push(id.clone());
                }
                continue;
            }
            let why = before.and_then(|through| new_reason(need, through));
            if let Some(why) = why {
                changes.came.push(Came {
                    chat: id.clone(),
                    workspace_label: need.workspace_label.clone(),
                    title: need.title.clone(),
                    why,
                });
            }
            if known || why.is_some() {
                still.insert(id.clone());
            }
        }
        changes.went.extend(self.told.drain());
        self.told = still;
        changes
    }
}

fn new_reason(need: &ChatNeed, through: Rev) -> Option<Why> {
    let new = |since: Option<Rev>| since.is_some_and(|rev| rev > through);
    if new(need.waiting_since) {
        Some(Why::WaitingOnYou)
    } else if new(need.stopped_since) {
        Some(Why::StoppedShort)
    } else if new(need.unread_since) {
        Some(Why::Finished)
    } else {
        None
    }
}
