use std::cell::{Cell, RefCell};
use std::ops::Deref;

use protocol::capability::Report;
use protocol::model::{Account, ClientMessageId, ReplyHeard, RunId, SessionId, SpokenThrough};
use rusqlite::Transaction;

use super::super::operations::Saved;
use super::super::{Appended, ArchiveAfterTurn, Judged};

/// A transaction on a chat's schedule, with what's to be told once it commits.
pub(in crate::store) struct Commit<'a> {
    tx: &'a Transaction<'a>,
    reading: Option<&'a SpokenThrough>,
    committed: RefCell<Committed>,
    receipt: RefCell<Option<Saved>>,
    pub(super) taken: Cell<Option<ClientMessageId>>,
}

/// What a chat's commits did, for its views, its followers and the bytes nothing names any more.
#[derive(Default)]
pub(crate) struct Committed {
    /// In the order they were logged.
    pub(crate) events: Vec<Appended>,
    pub(crate) turn_started: bool,
    pub(crate) told: Judged,
    /// The person did it, which moved when their workspace was last used.
    pub(crate) acted: bool,
    /// The account they last used by doing it, if that changed.
    pub(crate) account: Option<Account>,
    pub(crate) replies: Vec<ReplyHeard>,
    /// What its agent said of itself, which the hub keeps outside the log. After every event before it here.
    pub(crate) reports: Vec<(RunId, Report)>,
    /// What came of the archive its agent asked for after the turn, once the turn ended well.
    pub(crate) archive: Option<ArchiveAfterTurn>,
}

impl Committed {
    pub(super) fn extend(&mut self, later: Self) {
        let Self { events, turn_started, told, acted, account, replies, reports, archive } = later;
        self.turn_started |= turn_started;
        self.events.extend(events);
        self.told.extend(told);
        self.acted |= acted;
        self.account = account.or(self.account.take());
        self.replies.extend(replies);
        self.reports.extend(reports);
        self.archive = archive.or(self.archive.take());
    }
}

impl<'a> Commit<'a> {
    pub(super) fn new(tx: &'a Transaction<'a>, reading: Option<&'a SpokenThrough>) -> Self {
        Self { tx, reading, committed: RefCell::default(), receipt: RefCell::default(), taken: Cell::default() }
    }

    /// With the receipt of the operation it's for, which names the chat unless [`Self::receipt`] said otherwise.
    pub(super) fn finish(self, chat: &SessionId) -> (Committed, Saved) {
        let receipt = self.receipt.into_inner().unwrap_or_else(|| Saved::Session(chat.clone()));
        (self.committed.into_inner(), receipt)
    }

    pub(in crate::store) fn logged(&self, event: Appended) {
        self.committed.borrow_mut().events.push(event);
    }

    pub(in crate::store) fn told(&self, judged: Judged) {
        self.committed.borrow_mut().told.extend(judged);
    }

    /// The person did it, with the account they last used by doing so, if that changed.
    pub(in crate::store) fn acted(&self, account: Option<Account>) {
        let committed = Committed { acted: true, account, ..Committed::default() };
        self.committed.borrow_mut().extend(committed);
    }

    /// A chat came to name this account, which brought when it was last used up to date.
    pub(super) fn account_used(&self, account: Account) {
        self.committed.borrow_mut().account = Some(account);
    }

    pub(in crate::store) fn heard(&self, reply: ReplyHeard) {
        self.committed.borrow_mut().replies.push(reply);
    }

    pub(super) fn turn_started(&self) {
        self.committed.borrow_mut().turn_started = true;
    }

    pub(super) fn reported(&self, run: RunId, report: Report) {
        self.committed.borrow_mut().reports.push((run, report));
    }

    pub(super) fn archive_after_turn(&self, archive: ArchiveAfterTurn) {
        self.committed.borrow_mut().archive = Some(archive);
    }

    pub(in crate::store) fn receipt(&self, saved: Saved) {
        self.receipt.replace(Some(saved));
    }

    /// How far a device had read a reply out as this began.
    pub(in crate::store) fn reading(&self) -> Option<&SpokenThrough> {
        self.reading
    }
}

impl<'a> Deref for Commit<'a> {
    type Target = Transaction<'a>;

    fn deref(&self) -> &Self::Target {
        self.tx
    }
}
