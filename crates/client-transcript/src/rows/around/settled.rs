use client_core::Answered;
use protocol::capability::approvals::Decision;
use protocol::capability::asking::Question;
use protocol::client::reader::Item;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::rows) enum Settled {
    /// A question it says nothing of wasn't answered.
    Answered(Answered),
    /// Skipped, or closed with nobody left to answer it, such as when the turn was stopped.
    NotAnswered,
    /// The hub supplied no answer or one this client can't read.
    Unknown,
}

impl Settled {
    pub(super) fn read(item: &Item) -> Self {
        item.approval.as_ref().map_or(Self::Unknown, |reply| Self::from_decision(reply.decision.as_deref()))
    }

    fn from_decision(decision: Option<&Decision>) -> Self {
        match decision {
            Some(Decision::Answer { answers }) => Self::Answered(Answered(answers.clone())),
            Some(Decision::Deny { .. }) | None => Settled::NotAnswered,
            Some(
                Decision::Allow { .. }
                | Decision::ApprovePlan { .. }
                | Decision::KeepPlanning { .. }
                | Decision::Grant { .. }
                | Decision::Respond(_)
                | Decision::Unknown,
            ) => Settled::Unknown,
        }
    }

    pub(in crate::rows) fn answer_to(&self, at: usize, question: &Question) -> AnswerTo {
        match self {
            Settled::Answered(answered) => answered.to(at, question).map_or(AnswerTo::NotAnswered, AnswerTo::Said),
            Settled::NotAnswered => AnswerTo::NotAnswered,
            Settled::Unknown => AnswerTo::Unknown,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::rows) enum AnswerTo {
    Said(String),
    NotAnswered,
    Unknown,
}

#[cfg(test)]
mod tests {
    use client_core::Answered;
    use protocol::capability::approvals::Decision;
    use protocol::capability::asking::{Question, QuestionAnswer};
    use protocol::event::EventBody;
    use protocol::fixtures::{allow_once, cancelled, decided, deny, question as asked_as};
    use protocol::model::Seq;

    use super::{AnswerTo, Settled};
    use crate::fixtures::{asked_a_question as asked, event, log};

    fn question(text: &str) -> Question {
        asked_as(text, &[], false)
    }

    fn settled(closing: EventBody) -> Settled {
        let log = log([
            event(Seq::new(1), asked("a")),
            event(Seq::new(2), decided("b", deny(None))),
            event(Seq::new(3), closing),
        ]);
        Settled::read(log.item_of(Seq::FIRST).unwrap())
    }

    #[test]
    fn a_question_answered_keeps_what_was_answered_to_each() {
        let typed = |text: &str| QuestionAnswer { picked: Vec::new(), typed: Some(text.into()) };
        let answers = vec![typed("Blue"), QuestionAnswer::default()];

        let answered = settled(decided("a", Decision::Answer { answers: answers.clone() }));

        assert_eq!(answered.answer_to(0, &question("Red or blue?")), AnswerTo::Said("Blue".into()));
        assert_eq!(
            answered.answer_to(1, &question("Left out?")),
            AnswerTo::NotAnswered,
            "one left out wasn't answered"
        );
        assert_eq!(answered, Settled::Answered(Answered(answers)));
    }

    #[test]
    fn a_question_skipped_or_cut_short_was_not_answered() {
        let skipped = || decided("a", Decision::Answer { answers: vec![QuestionAnswer::default()] });
        assert_eq!(settled(cancelled("a")), Settled::NotAnswered);
        assert_eq!(settled(skipped()).answer_to(0, &question("Red or blue?")), AnswerTo::NotAnswered);
    }

    #[test]
    fn what_was_answered_is_not_known_without_a_record_of_it() {
        let unknown = settled(decided("a", Decision::Unknown));

        assert_eq!(unknown, Settled::Unknown);
        assert_eq!(unknown.answer_to(0, &question("Red or blue?")), AnswerTo::Unknown);
        assert_eq!(settled(decided("a", allow_once())), Settled::Unknown, "a decision that answers no question");
        let never_closed = log([event(Seq::new(1), asked("a")), event(Seq::new(2), decided("b", deny(None)))]);
        assert_eq!(
            Settled::read(never_closed.item_of(Seq::FIRST).unwrap()),
            Settled::Unknown,
            "only its own record closes it"
        );
    }
}
