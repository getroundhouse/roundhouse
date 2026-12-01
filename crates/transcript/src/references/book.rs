//! A chat shows the references drawn in sight in its last frame, while what draws them is shown.

use std::collections::HashMap;

use protocol::model::{ReferenceAsk, ReferenceSaid};

use crate::linked_images::Waiter;

pub(super) struct Book<W> {
    known: HashMap<ReferenceAsk, Known<W>>,
    this_frame: Vec<(ReferenceAsk, W)>,
    pub(super) settling: bool,
    pub(super) shown: Vec<ReferenceAsk>,
    /// Whether it's hidden, as a chat is behind another's tab, so it shows none, whatever it draws.
    pub(super) hidden: bool,
}

struct Known<W> {
    /// `None` until the hub has said.
    said: Option<ReferenceSaid>,
    drawn_by: Vec<W>,
}

impl<W: Waiter> Book<W> {
    pub(super) fn new() -> Self {
        Self { known: HashMap::new(), this_frame: Vec::new(), settling: false, shown: Vec::new(), hidden: false }
    }

    /// `said` is kept unless it's nothing, since what the hub sent stays until it's no longer shown. Returns what's
    /// known of it, and whether this frame's end is yet to be seen to.
    pub(super) fn drawn(
        &mut self,
        ask: &ReferenceAsk,
        drawer: W,
        said: Option<ReferenceSaid>,
    ) -> (Option<ReferenceSaid>, bool) {
        let known = self.known.entry(ask.clone()).or_insert_with(|| Known { said: None, drawn_by: Vec::new() });
        if !known.drawn_by.contains(&drawer) {
            known.drawn_by.push(drawer);
        }
        if said.is_some() {
            known.said = said;
        }
        let said = known.said.clone();
        if !self.this_frame.iter().any(|(drawn, by)| drawn == ask && *by == drawer) {
            self.this_frame.push((ask.clone(), drawer));
        }
        (said, !std::mem::replace(&mut self.settling, true))
    }

    /// Returns what's shown from now on, if it isn't what was shown, in whatever order.
    pub(super) fn settled(&mut self, in_sight: impl Fn(&W) -> bool) -> Option<Vec<ReferenceAsk>> {
        self.settling = false;
        let mut drawn = Vec::new();
        for (ask, by) in std::mem::take(&mut self.this_frame) {
            if !self.hidden && in_sight(&by) && !drawn.contains(&ask) {
                drawn.push(ask);
            }
        }
        if drawn.len() == self.shown.len() && drawn.iter().all(|ask| self.shown.contains(ask)) {
            return None;
        }
        self.shown.clone_from(&drawn);
        Some(drawn)
    }

    /// Returns what drew those that changed, each once.
    pub(super) fn heard(&mut self, said: impl Fn(&ReferenceAsk) -> Option<ReferenceSaid>) -> Vec<W> {
        let mut drawers = Vec::new();
        for (ask, known) in &mut self.known {
            let Some(now) = said(ask) else { continue };
            if known.said.as_ref() == Some(&now) {
                continue;
            }
            known.said = Some(now);
            for drawer in std::mem::take(&mut known.drawn_by) {
                if !drawers.contains(&drawer) {
                    drawers.push(drawer);
                }
            }
        }
        drawers
    }
}

#[cfg(test)]
mod tests {
    use protocol::model::{GithubRepositoryName, IssueNumber};

    use super::*;

    fn ask(number: u64) -> ReferenceAsk {
        ReferenceAsk { repository: GithubRepositoryName::named("o/r"), number: IssueNumber::try_from(number).unwrap() }
    }

    fn found(title: &str) -> ReferenceSaid {
        ReferenceSaid::of(Some(&protocol::fixtures::issue("o/r", 12, title))).unwrap()
    }

    #[test]
    fn what_a_frame_draws_is_what_is_shown() {
        let mut book = Book::<u32>::new();
        assert!(book.drawn(&ask(12), 1, None).1, "the frame's first");
        assert!(!book.drawn(&ask(13), 2, None).1);
        assert_eq!(book.settled(|_| true), Some(vec![ask(12), ask(13)]));
        book.drawn(&ask(13), 2, None);
        book.drawn(&ask(12), 1, None);
        assert_eq!(book.settled(|_| true), None, "the same again, in another order");
        book.drawn(&ask(13), 2, None);
        assert_eq!(book.settled(|_| true), Some(vec![ask(13)]), "#12 out of view");
        assert_eq!(book.settled(|_| true), Some(Vec::new()), "a frame that draws none");
    }

    #[test]
    fn only_what_is_drawn_in_sight_while_shown_is_shown() {
        let mut book = Book::<u32>::new();
        book.drawn(&ask(12), 1, None);
        book.drawn(&ask(13), 2, None);
        book.drawn(&ask(12), 2, None);
        assert_eq!(book.settled(|by| *by == 2), Some(vec![ask(13), ask(12)]), "#12 drawn in sight too");
        book.drawn(&ask(12), 1, None);
        assert_eq!(book.settled(|by| *by == 2), Some(Vec::new()), "drawn only out of sight");

        book.drawn(&ask(12), 2, None);
        book.hidden = true;
        assert_eq!(book.settled(|_| true), None, "none while hidden");
        book.hidden = false;
        book.drawn(&ask(12), 2, None);
        assert_eq!(book.settled(|_| true), Some(vec![ask(12)]));
    }

    #[test]
    fn what_drew_one_is_told_when_the_hub_word_on_it_changes() {
        let mut book = Book::<u32>::new();
        book.drawn(&ask(12), 1, None);
        book.drawn(&ask(12), 2, None);

        assert_eq!(book.heard(|_| Some(found("A"))), [1, 2]);
        assert_eq!(book.heard(|_| Some(found("A"))), Vec::<u32>::new(), "the same");
        assert_eq!(book.drawn(&ask(12), 3, None).0, Some(found("A")), "kept while the hub says nothing of it");
        assert_eq!(book.heard(|_| Some(found("B"))), [3], "those that drew it since it was last told");
    }
}
