use std::cell::RefCell;
use std::ops::Deref;

use protocol::capability::Report;
use protocol::event::EventBody;
use protocol::event::titles::Outcome;
use protocol::model::{Account, ChatId, ReplyHeard, RunId, SpokenThrough};
use rusqlite::Transaction;

use super::super::accounts::Named;
use super::super::operations::Saved;
use super::super::{Appended, ArchiveAfterTurn, Fact, Judged};

/// A transaction on a chat's schedule, with what's to be told once it commits.
pub(in crate::store) struct Commit<'a> {
    tx: &'a Transaction<'a>,
    reading: Option<&'a SpokenThrough>,
    committed: RefCell<Committed>,
    receipt: RefCell<Option<Saved>>,
}

/// What a chat's commits did, for its views, its followers and the bytes nothing names any more.
#[derive(Default)]
pub(crate) struct Committed {
    /// In the order they were logged.
    pub(crate) events: Vec<Appended>,
    pub(crate) facts: Vec<Fact>,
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
    pub(super) fn extend(&mut self, later: Self) {
        self.facts.extend(later.facts);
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
        Self { tx, reading, committed: RefCell::default(), receipt: RefCell::default() }
    }

    /// With the receipt of the operation it's for, which names the chat unless [`Self::receipt`] said otherwise.
    pub(super) fn finish(self, chat: &ChatId) -> (Committed, Saved) {
        let receipt = self.receipt.into_inner().unwrap_or_else(|| Saved::Chat(chat.clone()));
        (self.committed.into_inner(), receipt)
    }

    pub(in crate::store) fn logged(&self, event: Appended) {
        let mut committed = self.committed.borrow_mut();
        let body = &event.event.body;
        let named = matches!(body, EventBody::ChatTitleChecked(result) if result.workspace_named)
            || matches!(body, EventBody::WorkspaceTitleChecked(result) if result.check.outcome == Outcome::Changed);
        if event.by_the_person || named {
            committed.facts.push(Fact::Workspace);
        }
        if named || matches!(body, EventBody::ChatTitleChecked(result) if result.check.outcome == Outcome::Changed) {
            committed.facts.push(Fact::Title);
        }
        if body.approval_change().is_some() {
            committed.facts.push(Fact::Decision);
        }
        if event.question.is_some() {
            committed.facts.push(Fact::Questions);
        }
        committed.events.push(event);
    }

    /// The chat's revision and the rest of its schedule are compared as it's saved.
    pub(in crate::store) fn changed(&self, fact: Fact) {
        self.committed.borrow_mut().facts.push(fact);
    }

    pub(in crate::store) fn told(&self, judged: Judged) {
        self.committed.borrow_mut().told.extend(judged);
    }

    /// The person did it, with the account they last used by doing so, if that changed.
    pub(in crate::store) fn acted(&self, account: Option<Account>) {
        let mut committed = self.committed.borrow_mut();
        committed.facts.push(Fact::Workspace);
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
