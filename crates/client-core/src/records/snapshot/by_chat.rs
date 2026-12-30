use std::collections::HashMap;
use std::sync::Arc;

use protocol::model::ChatId;

use super::super::Taken;
use super::super::of_chat::OfChat;
use super::copies::{Copies, Group};

#[derive(Debug)]
pub(in super::super) struct ChatsListed<R: OfChat> {
    /// In the order views read them. Each is shared, since one can hold a lot, such as all of a file a subagent's call
    /// wrote.
    chats: HashMap<ChatId, Group<Arc<R>>>,
    at: HashMap<ChatId, HashMap<R::Id, usize>>,
}

impl<R: OfChat> Default for ChatsListed<R> {
    fn default() -> Self {
        ChatsListed { chats: HashMap::new(), at: HashMap::new() }
    }
}

impl<R: OfChat> ChatsListed<R> {
    pub(in super::super) fn of<'a>(held: impl Iterator<Item = (&'a ChatId, Vec<(Arc<R>, Taken)>)>) -> Self {
        let order = |a: &Arc<R>, b: &Arc<R>| R::order(a, b);
        let chats: HashMap<ChatId, Group<Arc<R>>> =
            held.map(|(chat, its)| (chat.clone(), Group::of(its, order))).collect();
        let at = chats.iter().map(|(chat, its)| {
            let at = its.items.iter().enumerate().map(|(at, record)| (record.id(), at));
            (chat.clone(), at.collect())
        });
        ChatsListed { at: at.collect(), chats }
    }

    pub(super) fn of_chat(&self, chat: &ChatId) -> &[Arc<R>] {
        self.chats.get(chat).map_or(&[], |its| &its.items)
    }

    pub(super) fn find(&self, chat: &ChatId, id: &R::Id) -> Option<&Arc<R>> {
        let at = self.at.get(chat)?.get(id)?;
        self.chats.get(chat).map(|its| &its.items[*at])
    }

    pub(super) fn copies(&self, chat: &ChatId) -> Option<Copies> {
        self.chats.get(chat).map(|its| its.copies)
    }
}
