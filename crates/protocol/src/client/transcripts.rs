//! A chat reads its outline. The palette searches across chats and previews one exchange at a time.

use std::time::Duration;

use super::log::{Exchange, TranscriptGroup, TranscriptScope};
use crate::client_to_hub::RPC_TIMEOUT;
use crate::find::NeedleError;
use crate::find::transcript::TranscriptMode;
use crate::model::{CompactionLine, Place, PromptFrom, PromptLine, Seq, SessionId};

/// Both lists are in recording order at one log boundary. A prompt keeps its original sequence
/// when its settlement moves it among the main conversation's rows.
#[rrpc::message]
#[derive(Debug, PartialEq, Eq)]
pub struct Outline {
    #[n(1)]
    pub session: SessionId,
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

    pub fn validate(&self, session: &SessionId, cursor: Option<OutlineCursor>) -> rrpc::Result<()> {
        let from = cursor.map_or(Seq::FIRST, |c| c.from);
        let on_page = |seq: Seq| seq >= from && self.next.is_none_or(|next| seq < next);
        let placed = |seq: Seq, place: Place| place >= Place::FIRST && place.get() <= seq.get() && seq <= self.through;
        let valid = &self.session == session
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

impl From<Spelling> for TranscriptMode {
    fn from(mode: Spelling) -> Self {
        match mode {
            Spelling::AsTyped => Self::AsTyped,
            Spelling::AllowTypos => Self::AllowTypos,
        }
    }
}

#[rrpc::message(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MatchRef(pub [u8; 32]);

#[rrpc::message(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Boundary(pub [u8; 32]);

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Search {
    #[n(1)]
    pub query: String,
    #[n(2)]
    pub scope: TranscriptScope,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    #[n(1)]
    pub summary: TranscriptGroup,
    /// Valid only for the same caller, search, spelling mode and ordered messages.
    #[n(2)]
    pub matches: MatchRef,
}

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    #[n(1)]
    pub start: u32,
    #[n(2)]
    pub boundary: Boundary,
}

#[must_use]
#[rrpc::message]
#[derive(Debug, PartialEq, Eq)]
pub enum SearchOutcome {
    #[n(1)]
    Found {
        #[n(1)]
        mode: Spelling,
        #[n(2)]
        groups: Vec<Group>,
        #[n(3)]
        next: Option<Cursor>,
    },
    #[n(2)]
    Invalid(#[n(1)] NeedleError),
    #[n(3)]
    CursorExpired,
}

#[must_use]
#[rrpc::message]
#[derive(Debug, PartialEq, Eq)]
pub enum PreviewOutcome {
    #[n(1)]
    Found(#[n(1)] Exchange),
    #[n(2)]
    MatchesExpired,
    #[n(3)]
    OutOfRange,
    #[n(4)]
    Invalid(#[n(1)] NeedleError),
}

#[rrpc::service]
pub trait Transcripts {
    /// Snapshot only. Subscribe to the session first for subsequent events and changes of place.
    #[subscription]
    fn outline(session: SessionId, cursor: Option<OutlineCursor>) -> Snapshot<OutlineOutcome>;

    /// Keep all pages at one boundary, including the decision to check spelling.
    #[rpc(timeout = SEARCH_TIMEOUT, retry = safe)]
    fn search(search: Search, cursor: Option<Cursor>) -> Query<SearchOutcome>;

    /// Zero selects the best match. Newer messages win ties, then higher chat IDs and sequences.
    #[rpc(timeout = RPC_TIMEOUT, retry = safe)]
    fn preview(search: Search, mode: Spelling, group: Group, offset: u64) -> Query<PreviewOutcome>;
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
        let session = SessionId::from("chat");
        let outline = Outline {
            session: session.clone(),
            through: at.seq,
            prompts: vec![prompt, update],
            compactions: Vec::new(),
            next: None,
        };
        let mut read: Outline = rrpc::decode(&rrpc::encode(&outline).unwrap()).unwrap();
        assert_eq!(read, outline);
        read.validate(&session, None).unwrap();
        assert_eq!(read.validate(&"other".into(), None), Err(rrpc::Error::Malformed));
        let mut cursor = OutlineCursor { from: read.prompts[0].seq(), through: read.through };
        read.validate(&session, Some(cursor)).unwrap();
        read.next = Some(cursor.from);
        assert_eq!(read.validate(&session, Some(cursor)), Err(rrpc::Error::Malformed));
        read.next = None;
        cursor.from = Seq::FIRST;
        assert_eq!(read.validate(&session, Some(cursor)), Err(rrpc::Error::Malformed));
        cursor.from = read.prompts[0].seq();
        cursor.through = Seq::new(7);
        assert_eq!(read.validate(&session, Some(cursor)), Err(rrpc::Error::Malformed));
        read.through = Seq::new(5);
        assert_eq!(read.validate(&session, None), Err(rrpc::Error::Malformed));
    }
}
