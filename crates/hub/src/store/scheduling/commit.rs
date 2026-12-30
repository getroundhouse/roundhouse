use std::cell::{Cell, RefCell};
use std::ops::Deref;

use protocol::capability::Report;
use protocol::model::{Account, ChatId, ReplyHeard, RunId, SpokenThrough};
use rusqlite::Transaction;

use super::super::accounts::Named;
use super::super::operations::Saved;
use super::super::{Appended, ArchiveAfterTurn, Judged};

/// A transaction on a chat's schedule, with what's to be told once it commits.
pub(in crate::store) struct Commit<'a> {
    tx: &'a Transaction<'a>,
    reading: Option<&'a SpokenThrough>,
    committed: RefCell<Committed>,
    receipt: RefCell<Option<Saved>>,
    pub(super) replied: Cell<bool>,
    pub(super) queue_changed: Cell<bool>,
    pub(super) tasks_changed: Cell<bool>,
}

/// How far a refresh has to reach. A person's action also moves the workspace's last-used time.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Rows {
    #[default]
    None,
    Chat,
    ChatAndWorkspace,
}

/// What a chat's commits did, for its views, its followers and the bytes nothing names any more.
#[derive(Default)]
pub(crate) struct Committed {
    /// In the order they were logged.
    pub(crate) events: Vec<Appended>,
    rows: Rows,
    pub(crate) turn_started: bool,
    pub(crate) turn_ended: bool,
    pub(crate) forget_cache: bool,
    pub(crate) told: Judged,
    /// The account they last used by doing it, if that changed.
    pub(crate) account: Option<Account>,
    pub(crate) replies: Vec<ReplyHeard>,
    /// What its agent said of itself, which the hub keeps outside the log. After every event before it here.
    pub(crate) reports: Vec<(RunId, Report)>,
    /// What came of the archive its agent asked for after the turn, once the turn ended well.
    pub(crate) archive: Option<ArchiveAfterTurn>,
}

impl Committed {
    pub(crate) fn chat_changed(&self) -> bool {
        self.rows != Rows::None
    }

    pub(crate) fn workspace_changed(&self) -> bool {
        self.rows == Rows::ChatAndWorkspace
    }

    pub(super) fn refresh_chat(&mut self) {
        self.rows = self.rows.max(Rows::Chat);
    }

    pub(super) fn extend(&mut self, later: Self) {
        self.rows = self.rows.max(later.rows);
        self.turn_started |= later.turn_started;
        self.turn_ended |= later.turn_ended;
        if later.forget_cache {
            self.forget_cache = true;
            self.reports.retain(|(_, report)| !matches!(report, Report::Cache { .. }));
        }
        self.events.extend(later.events);
        self.told.extend(later.told);
        self.account = later.account.or(self.account.take());
        self.replies.extend(later.replies);
        self.reports.extend(later.reports);
        self.archive = later.archive.or(self.archive.take());
    }
}

impl<'a> Commit<'a> {
    pub(super) fn new(tx: &'a Transaction<'a>, reading: Option<&'a SpokenThrough>) -> Self {
        Self {
            tx,
            reading,
            committed: RefCell::new(Committed { rows: Rows::Chat, ..Committed::default() }),
            receipt: RefCell::default(),
            replied: Cell::default(),
            queue_changed: Cell::default(),
            tasks_changed: Cell::default(),
        }
    }

    /// With the receipt of the operation it's for, which names the chat unless [`Self::receipt`] said otherwise.
    pub(super) fn finish(self, chat: &ChatId) -> (Committed, Saved) {
        let receipt = self.receipt.into_inner().unwrap_or_else(|| Saved::Chat(chat.clone()));
        (self.committed.into_inner(), receipt)
    }

    pub(in crate::store) fn logged(&self, event: Appended) {
        let mut committed = self.committed.borrow_mut();
        if event.by_the_person {
            committed.rows = Rows::ChatAndWorkspace;
        }
        committed.events.push(event);
    }

    pub(in crate::store) fn told(&self, judged: Judged) {
        self.committed.borrow_mut().told.extend(judged);
    }

    /// The person did it, with the account they last used by doing so, if that changed.
    pub(in crate::store) fn acted(&self, account: Option<Account>) {
        let mut committed = self.committed.borrow_mut();
        committed.rows = Rows::ChatAndWorkspace;
        if account.is_some() {
            committed.account = account;
        }
    }

    pub(super) fn assigned(&self, named: Named) {
        if named.chat {
            self.forget_cache();
        }
        if let Some(account) = named.account {
            self.committed.borrow_mut().account = Some(account);
        }
    }

    pub(in crate::store) fn forget_cache(&self) {
        self.committed.borrow_mut().forget_cache = true;
    }

    /// Only the worker cursor can have moved. Reports reach their own readers separately.
    pub(super) fn cursor_only(&self) {
        self.committed.borrow_mut().rows = Rows::None;
    }

    pub(super) fn turn_ended(&self) {
        self.committed.borrow_mut().turn_ended = true;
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
