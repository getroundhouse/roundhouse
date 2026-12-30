use protocol::client::chat_lists::ChatRow;
use protocol::client::chats::ChatMeta;
use protocol::model::{ChatId, Seq};

use crate::{ClientError, Hub, Reply, refusals};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Read,
    /// Marks the newest reply unread again.
    Unread,
}

impl Mark {
    pub fn word(self) -> &'static str {
        match self {
            Mark::Read => "read",
            Mark::Unread => "unread",
        }
    }

    /// `chat` is the copy that was shown, so a reply that has come since isn't marked read unseen.
    pub fn chat(self, hub: &Hub, chat: &ChatRow) -> Reply<()> {
        self.send(hub, [(chat.id.clone(), chat.reply_seq)])
    }

    pub fn open_chat(self, hub: &Hub, chat: &ChatMeta) -> Reply<()> {
        self.send(hub, [(chat.id.clone(), chat.reading.reply_seq)])
    }

    /// Stops at the first the hub refuses.
    pub fn chats(self, hub: &Hub, chats: Vec<ChatRow>) -> Reply<()> {
        self.send(hub, chats.into_iter().map(|chat| (chat.id, chat.reply_seq)))
    }

    fn send(self, hub: &Hub, chats: impl IntoIterator<Item = (ChatId, Seq)>) -> Reply<()> {
        let connection = match hub.ready() {
            Ok(connection) => connection,
            Err(e) => return Reply::now(Err(e)),
        };
        // A later Mark Unread must wait even for a chat the workspace read hasn't reached yet.
        let marks: Vec<_> = chats.into_iter().map(|(id, reply)| (connection.line_up_mark(&id), id, reply)).collect();
        connection.start(move |connection| {
            for (place, id, reply) in marks {
                place.wait_turn();
                match self {
                    Mark::Read => connection.chat_mark_read(&id, reply)?,
                    Mark::Unread => connection.chat_mark_unread(&id)?,
                }
            }
            Ok(())
        })
    }

    pub fn couldnt_mark_the_chat(self, e: &ClientError) -> String {
        refusals::couldnt(&format!("mark the chat {}", self.word()), e)
    }

    pub fn couldnt_mark_the_workspace(self, e: &ClientError) -> String {
        refusals::couldnt(&format!("mark the workspace {}", self.word()), e)
    }
}

/// Read every unread open chat. With none unread, mark the last worked in open chat with a reply unread.
pub fn workspace_marking(chats: &[ChatRow], unread: impl Fn(&ChatRow) -> bool) -> Option<(Mark, Vec<ChatRow>)> {
    let open = || chats.iter().filter(|chat| chat.is_open());
    let unread: Vec<_> = open().filter(|chat| unread(chat)).cloned().collect();
    if !unread.is_empty() {
        return Some((Mark::Read, unread));
    }
    let replied = ChatRow::last_worked_in(open().filter(|chat| chat.has_reply()));
    replied.map(|chat| (Mark::Unread, vec![chat.clone()]))
}
