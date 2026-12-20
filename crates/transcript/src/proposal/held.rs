//! While the tab is in sight, or has something chosen or written in it that isn't sent, a revision the agent writes is
//! held back until the person asks for it, and nothing can be sent meanwhile, since the hub refuses a response to a
//! revision the agent has replaced. What's chosen goes on to it only where the option is still there under its letter,
//! since the agent keeps a letter only for an option it keeps.

use std::sync::Arc;

use gpui_kit::Context;
use protocol::model::{OptionPlace, Proposal, ProposalQuestion, Proposed, RevisionNumber};

use super::answering::Answering;
use super::view::ProposalView;

impl ProposalView {
    pub fn set_proposal(&mut self, proposal: Arc<Proposal>, cx: &mut Context<Self>) {
        if Arc::ptr_eq(self.newest.as_ref().unwrap_or(&self.proposal), &proposal) {
            return;
        }
        if proposal.current.number == self.proposal.current.number {
            if proposal.current.response.is_some() {
                self.answering.confirmed();
            }
            self.newest = None;
            self.proposal = proposal;
        } else if self.waits() && (self.in_sight || self.has_unsent(cx)) {
            self.newest = Some(proposal);
        } else {
            self.go_on_to(proposal, cx);
        }
        // Once it's answered, as from another client, there's no note to dictate into.
        self.follow_dictation(cx);
        cx.notify();
    }

    pub fn held_back(&self) -> Option<RevisionNumber> {
        self.newest.as_ref().map(|newest| newest.current.number)
    }

    /// While a response is on its way the page stays, until the hub says whether it kept it.
    pub fn show_newest(&mut self, cx: &mut Context<Self>) {
        if self.answering.going() {
            return;
        }
        let Some(newest) = self.newest.take() else { return };
        self.go_on_to(newest, cx);
        self.follow_dictation(cx);
        cx.notify();
    }

    /// Once a response is sent, shows the newer revision held back, which was written after it, with nothing chosen or
    /// written.
    pub(super) fn sent_before_a_revision(&mut self, cx: &mut Context<Self>) {
        let Some(newest) = self.newest.take() else { return };
        self.let_go(cx);
        self.proposal = newest;
        self.scroll_to_top();
    }

    /// What's chosen and written goes on to it while the revision shown still waits for the person, and is let go once
    /// that one is responded to or withdrawn.
    fn go_on_to(&mut self, newest: Arc<Proposal>, cx: &mut Context<Self>) {
        if self.waits() {
            let chosen = carried(&self.answering.chosen, &self.proposal.current.proposed, &newest.current.proposed);
            self.answering.carry_writing(&self.proposal.current.proposed, &newest.current.proposed);
            self.answering.carry_to(chosen);
        } else {
            self.let_go(cx);
        }
        self.newest = None;
        self.proposal = newest;
        self.scroll_to_top();
    }

    fn let_go(&mut self, cx: &mut Context<Self>) {
        self.end_dictation(cx);
        self.answering = Answering::default();
    }
}

/// Only identify a question by its words when there's exactly one match in each revision.
pub(super) fn original_question(from: &Proposed, to: &Proposed, question: &ProposalQuestion) -> Option<usize> {
    let same =
        |q: &ProposalQuestion| q.header.trim() == question.header.trim() && q.text.trim() == question.text.trim();
    let mut found = from.questions.iter().enumerate().filter(|(_, q)| same(q));
    let (at, _) = found.next()?;
    (found.next().is_none() && to.questions.iter().filter(|q| same(q)).count() == 1).then_some(at)
}

/// A question that's moved or renamed starts with nothing chosen, rather than with another question's choice.
pub(super) fn carried(chosen: &[Option<OptionPlace>], from: &Proposed, to: &Proposed) -> Vec<Option<OptionPlace>> {
    let still_offered = |(at, question): (usize, &ProposalQuestion)| {
        let same_header = |q: &&ProposalQuestion| q.header.trim() == question.header.trim();
        let before = from.questions.get(at).filter(same_header)?;
        // A repeated heading alone can't tell which question kept the option.
        let repeated = |proposal: &Proposed| proposal.questions.iter().filter(same_header).nth(1).is_some();
        if (repeated(from) || repeated(to)) && original_question(from, to, question) != Some(at) {
            return None;
        }
        let letter = before.letter(chosen.get(at).copied().flatten()?)?;
        question.place_of(letter)
    };
    to.questions.iter().enumerate().map(still_offered).collect()
}
