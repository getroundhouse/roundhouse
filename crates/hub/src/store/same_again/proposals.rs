use protocol::fixtures;
use protocol::model::{Choice, ClientRequestId, OptionPlace, Response, Rev, RevisionNumber, Withdrawal};

use super::super::{AnswerToKeep, Made, NewRevision, Revising, Schedule, Store, Withdrawing};
use super::rule::Said;

pub(super) fn proposal(store: &Store) -> Rev {
    store.get_proposal(&"p".into()).unwrap().rev
}

pub(super) fn propose(store: &Store) -> Said {
    let (Made::New(proposal) | Made::Earlier(proposal)) =
        store.insert_proposal(&fixtures::proposal("p"), &"k".into()).unwrap().0;
    Said::record(&proposal)
}

pub(super) fn proposed(store: &Store) {
    propose(store);
}

/// Answers `p`, as a client does when it sends its answer again.
pub(super) fn answer(store: &Store) -> Said {
    let answered = Response::Chose(Choice { chosen: vec![OptionPlace(1)], note: String::new(), at_ms: 5 });
    let keep = AnswerToKeep {
        revision: RevisionNumber::FIRST,
        response: &answered,
        request: &ClientRequestId::from("r"),
        message: "m".into(),
        told: |_, _| "I chose B".into(),
    };
    Said::record(&store.answer_proposal(&mut Schedule::new("s".into()), &"p".into(), keep).unwrap())
}

pub(super) fn revise(store: &Store) -> Said {
    let proposed = fixtures::proposal("p").current.proposed;
    let revision =
        NewRevision { changed: "Dropped B.".into(), call: None, proposed, made_at_ms: 6, images: Vec::new() };
    match store.revise_proposal(&"p".into(), &revision, &"k2".into()).unwrap().0 {
        Revising::Wrote(Made::New(proposal) | Made::Earlier(proposal)) => Said::record(&proposal),
        Revising::Withdrawn(_) => panic!("not revised"),
    }
}

pub(super) fn withdraw(store: &Store) -> Said {
    let withdrawal = Withdrawal { why: "Decided".into(), call: None, at_ms: 7 };
    match store.withdraw_proposal(&"p".into(), &withdrawal).unwrap() {
        Withdrawing::Withdrew(proposal) | Withdrawing::Already(proposal) => Said::record(&proposal),
        Withdrawing::Settled(_) => panic!("not withdrawn"),
    }
}
