use crate::model::{AgentKind, CacheTtl, ChatId, Seq, Title, TitleSource, WorkspaceId};

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Expiration {
    #[n(1)]
    pub at_ms: i64,
    #[n(2)]
    pub ttl: CacheTtl,
}

#[rrpc::message(open)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Work {
    #[default]
    #[n(1)]
    Idle,
    #[n(2)]
    Background,
    #[n(3)]
    Failed,
    #[n(4)]
    Working,
    #[n(5)]
    Unknown,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatList {
    #[n(1)]
    pub workspace_id: WorkspaceId,
    /// Includes chats the person can reopen, in creation order.
    #[n(2)]
    pub chats: Vec<ChatRow>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatRow {
    #[n(1)]
    pub id: ChatId,
    #[n(2)]
    #[cbor(decode_with = "Title::decode_optional")]
    pub title: Option<Title>,
    #[n(3)]
    pub title_source: TitleSource,
    #[n(4)]
    pub created_at_ms: i64,
    #[n(5)]
    pub closed_at_ms: Option<i64>,
    #[n(6)]
    pub last_active_at_ms: i64,
    #[n(7)]
    pub reply_seq: Seq,
    #[n(8)]
    pub read_seq: Seq,
    #[n(9)]
    pub agent: AgentKind,
    #[n(10)]
    pub work: Work,
    /// The agent is blocked on approval.
    #[n(11)]
    pub waiting: bool,
    #[n(12)]
    pub drafted: bool,
    #[n(13)]
    pub expiration: Option<Expiration>,
    #[n(14)]
    pub run: Option<crate::model::RunId>,
    /// Includes follows and tasks that closing the chat would stop.
    #[n(15)]
    pub active: bool,
    /// Cards awaiting a reply, counted once per group of questions.
    #[n(16)]
    pub open_questions: u32,
}

impl Expiration {
    pub fn warns_at_ms(&self) -> Option<i64> {
        self.ttl.warns_at_ms(self.at_ms)
    }
}

impl ChatRow {
    pub fn last_worked_in<'a>(chats: impl IntoIterator<Item = &'a Self>) -> Option<&'a Self> {
        chats.into_iter().max_by_key(|chat| (chat.last_active_at_ms, chat.created_at_ms))
    }

    pub fn is_open(&self) -> bool {
        self.closed_at_ms.is_none()
    }

    pub fn unread(&self) -> bool {
        self.reply_seq > self.read_seq
    }

    pub fn has_reply(&self) -> bool {
        self.reply_seq != Seq::default()
    }

    pub fn label(&self) -> &str {
        self.title.as_deref().unwrap_or("Untitled")
    }
}

impl ChatList {
    pub fn last_worked_in(&self) -> Option<&ChatRow> {
        ChatRow::last_worked_in(self.chats.iter().filter(|chat| chat.is_open()))
    }
}

impl rrpc::Apply<Self> for ChatList {
    fn apply(&mut self, next: Self, _: u64) -> rrpc::Result<()> {
        if next.workspace_id != self.workspace_id {
            return Err(rrpc::Error::Malformed);
        }
        *self = next;
        Ok(())
    }
}
