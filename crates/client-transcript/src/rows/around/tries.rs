//! The agent's own failed requests in a row, the same failure each time, are one card, which the newest draws. The hub
//! says what each was a try at.

use protocol::client::reader::{Body, Item};
use protocol::event::{Started, Try};

use crate::folds::{Fold, Folds};
use crate::item_key::ItemKey;

const SHOWN_TRIES: usize = 4;

pub(in crate::rows) struct Tries<'a> {
    pub(in crate::rows) times: u32,
    /// Oldest first. Fewer than `times` in a long row.
    each: &'a [Try],
    /// By the oldest try, which stays the oldest as others join, so the fold stays as the person left it.
    pub(in crate::rows) fold: ItemKey,
    pub(in crate::rows) open: bool,
}

impl<'a> Tries<'a> {
    pub(super) fn of(item: &'a Item, folds: &Folds) -> Option<Self> {
        let Body::RequestFailed { again, tries, .. } = &item.body else { return None };
        let fold = ItemKey::Event(tries.first().map_or(item.order.id.seq, |oldest| oldest.from), 1);
        let open = folds.is_open(&fold, Fold::Earlier);
        Some(Self { times: again.map_or(1, |again| again.times), each: tries, fold, open })
    }

    /// A single try after a prompt, whose bubble is just above, or partway through a turn, whose work is, needs no
    /// line.
    pub(in crate::rows) fn says_each(&self) -> bool {
        match self.each {
            [] => false,
            [only] if self.times == 1 => matches!(only.started, Started::Tasks { .. } | Started::ByItself),
            _ => true,
        }
    }

    pub(in crate::rows) fn earlier(&self) -> usize {
        self.each.len().saturating_sub(SHOWN_TRIES)
    }

    /// Every one it says when they're open, and otherwise the newest few.
    pub(in crate::rows) fn shown(&self) -> &'a [Try] {
        if self.open { self.each } else { &self.each[self.earlier()..] }
    }
}

#[cfg(test)]
mod tests {
    use protocol::event::{Again, FailureKind, RequestFailure};
    use protocol::fixtures::item;
    use protocol::model::Seq;

    use super::*;

    fn card(times: u32, started: impl IntoIterator<Item = Started>) -> Item {
        let tries = (1..).zip(started).map(|(at, started)| Try { from: Seq::new(at), started, at_ms: 0 }).collect();
        let failure = RequestFailure {
            http_status: None,
            message: "You've reached your limit.".into(),
            kind: FailureKind::Limit,
            resets_at_ms: None,
        };
        let again = (times > 1).then_some(Again { previous: Seq::new(90), times });
        item(Seq::new(100), Body::RequestFailed { failure, again, tries })
    }

    fn by_itself(tries: usize) -> impl Iterator<Item = Started> {
        std::iter::repeat_n(Started::ByItself, tries)
    }

    #[test]
    fn a_single_try_has_a_line_only_when_nothing_above_says_what_it_was() {
        let says = |times, started| Tries::of(&card(times, started), &Folds::default()).unwrap().says_each();

        assert!(says(1, vec![Started::Tasks { ended: Vec::new() }]));
        assert!(says(1, vec![Started::ByItself]));
        assert!(!says(1, vec![Started::Prompt]), "its bubble is just above");
        assert!(!says(1, vec![Started::Partway]), "its work is just above");
        assert!(!says(1, vec![]), "a subagent's");
        assert!(says(2, vec![Started::Prompt, Started::Partway]));
    }

    /// They stay open as another try joins, since the fold is the oldest try's.
    #[test]
    fn the_earlier_tries_fold_past_the_newest_few() {
        let prompted = |more| std::iter::once(Started::Prompt).chain(by_itself(more));
        let (six, seven) = (card(6, prompted(5)), card(7, prompted(6)));
        let mut folds = Folds::default();

        let folded = Tries::of(&six, &folds).unwrap();
        folds.choose(folded.fold.clone(), Fold::Earlier, true);
        let open = Tries::of(&six, &folds).unwrap();
        let joined = Tries::of(&seven, &folds).unwrap();

        assert_eq!((folded.earlier(), folded.shown().len()), (2, SHOWN_TRIES));
        assert_eq!(folded.shown()[0].started, Started::ByItself, "the prompt is folded");
        assert_eq!(open.shown().len(), 6);
        assert_eq!(open.shown()[0].started, Started::Prompt, "oldest first");
        assert_eq!(joined.shown().len(), 7, "still open");
    }
}
