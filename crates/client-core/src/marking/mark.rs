use protocol::model::Session;

use crate::{ClientError, Connection, Hub, Reply, Result, refusals};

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
    pub fn chat(self, hub: &Hub, chat: &Session) -> Reply<()> {
        let chat = chat.clone();
        hub.start(move |connection| self.on(connection, &chat))
    }

    /// Stops at the first the hub refuses.
    pub fn chats(self, hub: &Hub, chats: Vec<Session>) -> Reply<()> {
        hub.start(move |connection| chats.iter().try_for_each(|chat| self.on(connection, chat)))
    }

    fn on(self, connection: &Connection, chat: &Session) -> Result<()> {
        let marked = match self {
            Mark::Read => connection.session_mark_read(&chat.id, chat.reply_seq),
            Mark::Unread => connection.session_mark_unread(&chat.id),
        };
        marked.map(drop)
    }

    pub fn couldnt_mark_the_chat(self, e: &ClientError) -> String {
        refusals::couldnt(&format!("mark the chat {}", self.word()), e)
    }

    pub fn couldnt_mark_the_workspace(self, e: &ClientError) -> String {
        refusals::couldnt(&format!("mark the workspace {}", self.word()), e)
    }
}

/// Reads every open chat with an unread reply, or with none, marks the newest reply unread again in the open chat
/// last worked in that has one. `None` when no open chat has a reply.
pub fn workspace_marking(chats: &[Session], unread: impl Fn(&Session) -> bool) -> Option<(Mark, Vec<Session>)> {
    let open = || chats.iter().filter(|chat| chat.is_open());
    let unread: Vec<Session> = open().filter(|chat| unread(chat)).cloned().collect();
    if !unread.is_empty() {
        return Some((Mark::Read, unread));
    }
    let replied = Session::last_worked_in(open().filter(|chat| chat.has_reply()));
    replied.map(|chat| (Mark::Unread, vec![chat.clone()]))
}
