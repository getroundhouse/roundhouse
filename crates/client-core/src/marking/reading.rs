//! A reply is read once its chat is showing in front, as `docs/spec/sidebar.md` says. One marked unread again while it
//! shows stays unread until the chat is shown again.

use protocol::client::chats::ChatMeta;
use protocol::model::{ChatId, Seq};

#[derive(Debug, Default)]
pub struct Reading {
    shown: Option<(ChatId, Seq)>,
}

impl Reading {
    /// Whether to mark `being_read` read: it has an unread reply, and either it wasn't being read before or the reply
    /// has come since.
    pub fn read(&mut self, being_read: Option<&ChatMeta>) -> bool {
        let Some(chat) = being_read else {
            self.shown = None;
            return false;
        };
        let shown_with = self.shown.as_ref().filter(|(id, _)| *id == chat.id).map(|(_, reply)| *reply);
        self.shown = Some((chat.id.clone(), chat.reading.reply_seq));
        chat.unread() && shown_with.is_none_or(|reply| chat.reading.reply_seq > reply)
    }

    /// Without a hub nothing is read, but a chat no longer `in_front` is forgotten, so coming back to it reads it once
    /// there's a hub.
    pub fn forget_unless(&mut self, in_front: Option<&ChatId>) {
        if self.shown.as_ref().is_some_and(|(id, _)| Some(id) != in_front) {
            self.shown = None;
        }
    }
}
