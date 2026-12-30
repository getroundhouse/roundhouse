//! A chat reads its outline. The palette searches across chats and previews one exchange at a time.

use std::num::NonZeroU32;
use std::time::Duration;

use super::log::{Exchange, TranscriptGroup, TranscriptScope};
use super::reader::{Document, Item, Matches, Part, PartRead, Span};
use super::window::{Delta, Moves, ReaderId, Snapshot, Window};
use crate::client_to_hub::RPC_TIMEOUT;
use crate::find::NeedleError;
use crate::find::transcript::TranscriptQuery;
use crate::model::{
    ChatId, ClientMessageId, CompactionLine, Place, PromptFrom, PromptLine, Seq, SettledAt, WorkspaceId,
};

/// Both lists are in recording order at one log boundary. A prompt keeps its original sequence
/// when its settlement moves it among the main conversation's rows.
#[rrpc::message]
#[derive(Debug, PartialEq, Eq)]
pub struct Outline {
    #[n(1)]
    pub chat: ChatId,
    #[n(2)]
    pub through: Seq,
    #[n(3)]
    pub prompts: Vec<PromptLine>,
    #[n(4)]
    pub compactions: Vec<CompactionLine>,
    /// First line outside this page. All settlements refer to the opening prefix.
    #[n(5)]
    pub next: Option<Seq>,
}

/// In recording order after the opening prefix. A settlement can move a prompt on any page.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutlineChange {
    #[n(1)]
    Prompt {
        #[n(1)]
        line: PromptLine,
        #[n(2)]
        client_msg_id: Option<ClientMessageId>,
    },
    #[n(2)]
    Settled {
        #[n(1)]
        prompt: Seq,
        #[n(2)]
        at: SettledAt,
    },
    #[n(3)]
    Compaction(#[n(1)] CompactionLine),
    #[n(4)]
    CompactionAsked {
        #[n(1)]
        seq: Seq,
        #[n(2)]
        client_msg_id: ClientMessageId,
    },
}

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutlineCursor {
    #[n(1)]
    pub through: Seq,
    #[n(2)]
    pub from: Seq,
}

#[must_use]
#[rrpc::message]
#[derive(Debug, PartialEq, Eq)]
pub enum OutlineOutcome {
    #[n(1)]
    Found(#[n(1)] Outline),
    #[n(2)]
    TranscriptMissing,
    #[n(3)]
    CursorExpired,
}

impl Outline {
    pub fn starts_at(&self, seq: Seq) -> bool {
        self.prompts.first().is_some_and(|line| line.seq() == seq)
            || self.compactions.first().is_some_and(|line| line.seq == seq)
    }

    pub fn validate(&self, chat: &ChatId, cursor: Option<OutlineCursor>) -> rrpc::Result<()> {
        let from = cursor.map_or(Seq::FIRST, |c| c.from);
        let on_page = |seq: Seq| seq >= from && self.next.is_none_or(|next| seq < next);
        let placed = |seq: Seq, place: Place| place >= Place::FIRST && place.get() <= seq.get() && seq <= self.through;
        let valid = &self.chat == chat
            && cursor.is_none_or(|c| c.through == self.through)
            && self.next.is_none_or(|next| next > from && next <= self.through)
            && (cursor.is_none() || self.starts_at(from))
            && (self.next.is_none() || !self.prompts.is_empty() || !self.compactions.is_empty())
            && self.prompts.is_sorted_by(|a, b| a.seq() < b.seq() && a.place() < b.place())
            && self.compactions.is_sorted_by(|a, b| a.seq < b.seq && a.place < b.place)
            && self.prompts.iter().all(|line| {
                if let PromptFrom::QuestionReply { asked, asked_at, .. } = line.author()
                    && (*asked >= line.seq() || *asked_at >= line.place() || !placed(*asked, *asked_at))
                {
                    return false;
                }
                on_page(line.seq())
                    && placed(line.seq(), line.place())
                    && line
                        .settled()
                        .is_none_or(|at| at.seq > line.seq() && at.place > line.place() && placed(at.seq, at.place))
            })
            && self.compactions.iter().all(|line| on_page(line.seq) && placed(line.seq, line.place));
        valid.then_some(()).ok_or(rrpc::Error::Malformed)
    }
}

// A short term can scan both prompts and replies across the hub. Preview scans only one workspace.
pub const SEARCH_TIMEOUT: Duration = Duration::from_secs(5);

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spelling {
    #[n(1)]
    AsTyped,
    #[n(2)]
    AllowTypos,
}

impl Spelling {
    pub fn parse(self, text: &str) -> Result<TranscriptQuery, NeedleError> {
        let query = TranscriptQuery::new(text)?;
        Ok(match self {
            Self::AsTyped => query.without_typos(),
            Self::AllowTypos => query,
        })
    }
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Search {
    #[n(1)]
    pub query: String,
    #[n(2)]
    pub scope: TranscriptScope,
}

#[must_use]
#[rrpc::message]
#[derive(Debug, PartialEq, Eq)]
pub enum SearchOutcome {
    #[n(1)]
    Found {
        #[n(1)]
        mode: Spelling,
        /// Every matching workspace, best first. Each `newest_ms` bounds that workspace's previews.
        #[n(2)]
        groups: Vec<TranscriptGroup>,
    },
    #[n(2)]
    Invalid(#[n(1)] NeedleError),
}

/// Both count the workspace's matches up to the search's newest, as they are now. A match that has gone since the
/// search moves the ones after it up.
#[must_use]
#[rrpc::message]
#[derive(Debug, PartialEq, Eq)]
pub enum PreviewOutcome {
    #[n(1)]
    Found {
        #[n(1)]
        exchange: Exchange,
        #[n(2)]
        count: u64,
    },
    #[n(2)]
    OutOfRange {
        #[n(1)]
        count: u64,
    },
    #[n(3)]
    Invalid(#[n(1)] NeedleError),
}

#[rrpc::service]
pub trait Transcripts {
    /// Includes questions, proposals, prompt cache readings and tool calls that started chats or workspaces,
    /// even outside the loaded window.
    #[subscription]
    fn related(chat: ChatId) -> Live<super::related_records::Snapshot, super::related_records::Update>;

    /// Watch from the first page. Read the remaining pages as snapshots before applying changes.
    #[subscription]
    fn outline(chat: ChatId, cursor: Option<OutlineCursor>) -> Live<OutlineOutcome, Vec<OutlineChange>>;

    /// One reply holds every workspace or the search fails.
    #[rpc(timeout = SEARCH_TIMEOUT)]
    fn search(search: Search) -> Query<SearchOutcome>;

    /// Zero selects the best match at or before `newest_ms`. Newer messages win ties, then higher chat IDs and
    /// sequences.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn preview(
        search: Search,
        mode: Spelling,
        workspace: WorkspaceId,
        newest_ms: i64,
        offset: u64,
    ) -> Query<PreviewOutcome>;

    #[subscription]
    fn follow(document: Document, initial: Window) -> Live<Snapshot, Delta>;

    #[rpc(timeout = RPC_TIMEOUT, ordering = Moves(reader))]
    fn move_window(reader: ReaderId, window: Window, generation: u64) -> Command<()>;

    #[rpc(timeout = RPC_TIMEOUT)]
    fn read_part(part: Part, range: Span, bytes: NonZeroU32) -> Query<PartRead>;

    /// The original request, including one made by a subagent, or None if no request occupies this sequence.
    /// Goes at client protocol 8. An app from before [`Waiting`](super::window::Waiting) asks for each one that way.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn approval(chat: ChatId, seq: Seq) -> Query<Option<Item>>;

    /// One finite snapshot. The transport pages its counts after the database read ends.
    #[subscription]
    fn find(document: Document, query: String) -> Snapshot<Matches>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capability::asking::QuestionAnswer;
    use crate::model::{FollowNews, PullRequestNumber, QuestionReply, SettledAt, Settlement};

    #[test]
    fn an_outline_keeps_the_author_and_binds_the_jump_to_this_log_and_prefix() {
        let answer = QuestionAnswer { picked: vec![2], typed: Some("With tests".into()) };
        let from = PromptFrom::QuestionReply {
            question_id: "q".into(),
            asked: Seq::new(2),
            asked_at: Place::FIRST,
            reply: Box::new(QuestionReply { by: Some("writer".into()), answers: vec![answer] }),
        };
        let at = SettledAt { seq: Seq::new(6), place: Place::new(4), how: Some(Settlement::Taken) };
        let prompt = PromptLine::new(Seq::new(4), "Answer", 0).placed(Place::new(2)).written_by(from).settled_at(at);
        let news = FollowNews::Gone { pull_request: PullRequestNumber::try_from(17).unwrap() };
        let update = PromptLine::new(Seq::new(5), "Gone", 0)
            .placed(Place::new(3))
            .written_by(PromptFrom::Follow { follow: "f".into(), news });
        let chat = ChatId::from("chat");
        let outline = Outline {
            chat: chat.clone(),
            through: at.seq,
            prompts: vec![prompt, update],
            compactions: Vec::new(),
            next: None,
        };
        let mut read: Outline = rrpc::decode(&rrpc::encode(&outline).unwrap()).unwrap();
        assert_eq!(read, outline);
        read.validate(&chat, None).unwrap();
        assert_eq!(read.validate(&"other".into(), None), Err(rrpc::Error::Malformed));
        let mut cursor = OutlineCursor { from: read.prompts[0].seq(), through: read.through };
        read.validate(&chat, Some(cursor)).unwrap();
        read.next = Some(cursor.from);
        assert_eq!(read.validate(&chat, Some(cursor)), Err(rrpc::Error::Malformed));
        read.next = None;
        cursor.from = Seq::FIRST;
        assert_eq!(read.validate(&chat, Some(cursor)), Err(rrpc::Error::Malformed));
        cursor.from = read.prompts[0].seq();
        cursor.through = Seq::new(7);
        assert_eq!(read.validate(&chat, Some(cursor)), Err(rrpc::Error::Malformed));
        read.through = Seq::new(5);
        assert_eq!(read.validate(&chat, None), Err(rrpc::Error::Malformed));
    }
}
