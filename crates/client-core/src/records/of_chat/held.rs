use std::cell::OnceCell;
use std::collections::HashMap;
use std::sync::Arc;

use protocol::model::{ChatId, Level, Rev};

use super::super::Taken;
use super::super::by_revision::ByRevision;
use super::super::snapshot::ChatsListed;
use super::OfChat;

#[derive(Debug)]
pub(crate) struct ByChat<R: OfChat> {
    held: ByRevision<R>,
    taken: Taken,
    shown: OnceCell<Arc<ChatsListed<R>>>,
}

impl<R: OfChat> Default for ByChat<R> {
    fn default() -> Self {
        ByChat { held: ByRevision::default(), taken: Taken::default(), shown: OnceCell::new() }
    }
}

impl<R: OfChat> ByChat<R> {
    pub(crate) fn apply(&mut self, record: R) -> bool {
        self.changed(|held, taken| held.apply(record, taken))
    }

    pub(crate) fn apply_list(&mut self, chat: &ChatId, list: &[R], at: Rev) -> bool {
        let list = list.iter().filter(|record| record.chat() == chat).map(std::borrow::Cow::Borrowed);
        let level = Level::Chat { id: chat.clone() };
        self.changed(|held, taken| held.merge(&level, at, list, taken))
    }

    pub(crate) fn remove(&mut self, chat: &ChatId, id: R::Id, rev: Rev) -> bool {
        self.changed(|held, taken| held.remove(&(chat.clone(), id), rev, taken))
    }

    pub(crate) fn forget(&mut self, level: &Level) -> bool {
        self.changed(|held, _| held.let_go(level))
    }

    pub(crate) fn connected_again(&mut self) {
        self.held.connected_again(&mut self.taken);
    }

    pub(in super::super) fn listed(&self) -> Arc<ChatsListed<R>> {
        let listed = self.shown.get_or_init(|| {
            let mut chats: HashMap<&ChatId, Vec<(Arc<R>, Taken)>> = HashMap::new();
            for ((chat, _), held) in &self.held.held {
                chats.entry(chat).or_default().push((held.copy.clone(), held.taken));
            }
            Arc::new(ChatsListed::of(chats.into_iter()))
        });
        listed.clone()
    }

    fn changed(&mut self, change: impl FnOnce(&mut ByRevision<R>, &mut Taken) -> bool) -> bool {
        let changed = change(&mut self.held, &mut self.taken);
        if changed {
            self.shown.take();
        }
        changed
    }
}
