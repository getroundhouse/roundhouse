use protocol::client::listed::SessionRecords;
use protocol::fixtures;
use protocol::model::{AnswerProblem, Choice, ClientRequestId, OptionPlace, Proposal, Response, RevisionNumber};
use protocol::prompt::{Prompt, PromptFrom};

use super::super::{Made, Store, StoreError, lock};
use super::{AnswerToKeep, Answering, NewRevision, Revising};
use crate::store::tests::store_with_session;

fn revise_to(store: &Store, newest: u32) {
    for number in 2..=newest {
        let mut proposed = fixtures::proposal("p").current.proposed;
        proposed.title = format!("Revision {number}");
        let revision = NewRevision { changed: "More".into(), call: None, proposed, made_at_ms: 0, images: Vec::new() };
        let Revising::Wrote(_) = store.revise_proposal(&"p".into(), &revision, &format!("k{number}").into()).unwrap().0
        else {
            panic!("not revised")
        };
    }
}

fn made(made: Made<Proposal>) -> (Proposal, bool) {
    match made {
        Made::New(proposal) => (proposal, true),
        Made::Earlier(proposal) => (proposal, false),
    }
}

#[test]
fn a_proposal_is_kept_once_for_its_ask_and_listed_by_its_chat_oldest_first() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let first = fixtures::proposal("p1");
    let second = fixtures::proposal("p2");

    let (kept, new) = made(store.insert_proposal(&first, &"k1".into()).unwrap().0);
    let (again, again_new) = made(store.insert_proposal(&fixtures::proposal("p3"), &"k1".into()).unwrap().0);
    store.insert_proposal(&second, &"k2".into()).unwrap();

    assert!(new && !again_new, "the same ask makes it once");
    assert_eq!(again, kept);
    assert!(kept.rev > protocol::model::Rev::default(), "it has a new revision");
    let SessionRecords { proposals: listed, rev, .. } = store.list_session_records(&"s".into()).unwrap();
    let ids: Vec<_> = listed.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["p1", "p2"]);
    assert!(rev >= listed[1].rev);
    assert_eq!(store.get_proposal(&"p1".into()).unwrap(), kept);
}

/// The hub wrote the prompt, for the proposal, and gave it an ID apart from the request's.
#[test]
fn a_proposal_is_answered_once_with_its_prompt_queued_in_its_chat() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let (proposed, _) = made(store.insert_proposal(&fixtures::proposal("p"), &"k".into()).unwrap().0);
    let answered = Response::Chose(Choice { chosen: vec![OptionPlace(1)], note: "Keep it small".into(), at_ms: 5 });
    let told = |_: &Proposal, _: &Response| Prompt::new("I chose B");
    let queue = || -> Vec<(String, PromptFrom)> {
        let session = store.get_session(&"s".into()).unwrap().session;
        session.queued.iter().map(|queued| (queued.client_msg_id.to_string(), queued.from.clone())).collect()
    };
    let told_of_p = || {
        vec![(
            "m1".to_string(),
            PromptFrom::ProposalResponse { by: None, proposal: "p".into(), revision: RevisionNumber::FIRST },
        )]
    };
    // The proposal it left, and whether it kept this answer: just now, from the same request before, or not at all.
    let answering = |request: &str, message: &str| {
        let request = ClientRequestId::from(request);
        let (answered, request, message, told) = (&answered, &request, message.into(), &told);
        let keep = AnswerToKeep { revision: RevisionNumber::FIRST, response: answered, request, message, told };
        match store.answer_proposal(&"p".into(), keep).unwrap() {
            Answering::Kept { proposal, .. } => (proposal, "new"),
            Answering::Again(proposal) => (proposal, "again"),
            Answering::Otherwise(proposal) => (proposal, "otherwise"),
            Answering::Revised(proposal) => (proposal, "revised"),
            Answering::Withdrawn(proposal) => (proposal, "withdrawn"),
            Answering::Refused(problem) => panic!("refused: {problem}"),
        }
    };

    let (kept, new) = answering("r1", "m1");
    let (again, same) = answering("r1", "m2");
    let (otherwise, other) = answering("r2", "m3");

    assert_eq!((new, same, other), ("new", "again", "otherwise"), "it's answered once");
    assert_eq!(kept.current.response.as_ref(), Some(&answered));
    assert_eq!((again, otherwise), (kept.clone(), kept.clone()), "another answer leaves the first");
    assert!(kept.rev > proposed.rev, "the feed tells clients of it");
    assert_eq!(queue(), told_of_p(), "its prompt queued once, by the hub's ID for it, from the proposal's answer");
    let request = ClientRequestId::from("r3");
    let (answered, request, told) = (&answered, &request, &told);
    let keep =
        AnswerToKeep { revision: RevisionNumber::FIRST, response: answered, request, message: "m4".into(), told };
    assert!(store.answer_proposal(&"nothing".into(), keep).is_err());
    assert_eq!(queue(), told_of_p());
}

#[test]
fn an_answer_whose_prompt_is_taken_out_of_the_queue_is_taken_back() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    store.insert_proposal(&fixtures::proposal("p"), &"k".into()).unwrap();
    revise_to(&store, 2);
    let answered = Response::Chose(Choice { chosen: vec![OptionPlace(1)], ..answered() });
    let told = |_: &Proposal, _: &Response| Prompt::new("I chose B");
    let request = ClientRequestId::from("r1");
    let answer = |message: &str| AnswerToKeep {
        revision: RevisionNumber(2),
        response: &answered,
        request: &request,
        message: message.into(),
        told: &told,
    };
    let Answering::Kept { proposal: kept, .. } = store.answer_proposal(&"p".into(), answer("m1")).unwrap() else {
        panic!("answered")
    };

    let taken = store.unqueue_prompt(&"s".into(), &"m1".into()).unwrap();

    let back = taken.taken_back.expect("its answer, taken back");
    assert_eq!((back.current.number, back.current.response), (RevisionNumber(2), None));
    assert!(back.rev > kept.rev, "the feed tells clients of it");
    assert!(taken.reading.session.session.queued.is_empty());
    let again = store.answer_proposal(&"p".into(), answer("m2")).unwrap();
    assert!(matches!(again, Answering::Kept { .. }), "the same request answers it afresh");
}

/// A chat's list stays as small however often its proposals are revised.
#[test]
fn only_a_proposals_newest_revision_is_listed_and_the_rest_are_read_a_page_at_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let (first, _) = made(store.insert_proposal(&fixtures::proposal("p"), &"k".into()).unwrap().0);

    revise_to(&store, 5);

    let listed = store.list_session_records(&"s".into()).unwrap().proposals;
    let newest = &listed[0];
    assert_eq!((newest.current.number, newest.current.proposed.title.as_str()), (RevisionNumber(5), "Revision 5"));
    assert!(newest.rev > first.rev, "the feed's copy is newer");
    let numbers = |from, limit| {
        let (revisions, newest) = store.proposal_revisions(&"p".into(), RevisionNumber(from), limit).unwrap();
        (revisions.iter().map(|revision| revision.number.0).collect::<Vec<_>>(), newest.0)
    };
    assert_eq!(numbers(1, 2), (vec![1, 2], 5));
    assert_eq!(numbers(4, 8), (vec![4, 5], 5));
    assert_eq!(numbers(6, 8), (vec![], 5));
    let (revisions, _) = store.proposal_revisions(&"p".into(), RevisionNumber::FIRST, 1).unwrap();
    assert_eq!(revisions, [first.current], "each as it was written");
    let unknown = store.proposal_revisions(&"nothing".into(), RevisionNumber::FIRST, 8);
    assert!(matches!(unknown, Err(StoreError::NotFound { .. })));
}

/// An answer to the revision before is left unkept, and one to a revision there isn't is refused.
#[test]
fn only_the_newest_revision_can_be_answered() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    store.insert_proposal(&fixtures::proposal("p"), &"k".into()).unwrap();
    revise_to(&store, 2);
    let answered = Response::Chose(Choice { chosen: vec![OptionPlace(1)], ..answered() });
    let (request, told) = (ClientRequestId::from("r1"), |_: &Proposal, _: &Response| Prompt::new("I chose B"));
    let answer = |revision| {
        let keep = AnswerToKeep { revision, response: &answered, request: &request, message: "m1".into(), told: &told };
        store.answer_proposal(&"p".into(), keep)
    };

    let revised = answer(RevisionNumber::FIRST).unwrap();
    let unwritten = answer(RevisionNumber(3));
    let kept = answer(RevisionNumber(2)).unwrap();

    assert!(matches!(revised, Answering::Revised(_)), "the revision before isn't answered");
    assert!(matches!(unwritten, Err(StoreError::NotFound { .. })));
    let Answering::Kept { proposal, .. } = kept else { panic!("the newest is answered") };
    assert_eq!(proposal.current.response.as_ref(), Some(&answered));
    let (revisions, _) = store.proposal_revisions(&"p".into(), RevisionNumber::FIRST, 8).unwrap();
    assert_eq!(revisions[0].response, None, "the one before is left as it was");
    let queued = store.get_session(&"s".into()).unwrap().session.queued;
    let told_of = PromptFrom::ProposalResponse { by: None, proposal: "p".into(), revision: RevisionNumber(2) };
    assert_eq!(queued.iter().map(|queued| &queued.from).collect::<Vec<_>>(), [&told_of], "it names the revision");
}

fn answered() -> Choice {
    Choice { chosen: Vec::new(), note: String::new(), at_ms: 5 }
}

/// Checked in the commit that would keep it, so an answer checked against an older copy isn't kept unchecked.
#[test]
fn an_answer_that_doesnt_fit_the_revision_is_refused_and_nothing_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    store.insert_proposal(&fixtures::proposal("p"), &"k".into()).unwrap();
    let unfit = Response::Chose(Choice { chosen: vec![OptionPlace(1), OptionPlace(0)], ..answered() });
    let request = ClientRequestId::from("r1");
    let told = |_: &Proposal, _: &Response| Prompt::new("I chose B, and A");
    let keep = AnswerToKeep {
        revision: RevisionNumber::FIRST,
        response: &unfit,
        request: &request,
        message: "m1".into(),
        told: &told,
    };

    let refused = store.answer_proposal(&"p".into(), keep).unwrap();

    assert!(matches!(refused, Answering::Refused(AnswerProblem::Unchosen { questions: 1 })), "one question, two picks");
    assert_eq!(store.get_proposal(&"p".into()).unwrap().current.response, None);
    assert!(store.get_session(&"s".into()).unwrap().session.queued.is_empty());
}

/// A hub that opens what a newer one wrote doesn't take a response it can't read for none, and keep another.
#[test]
fn a_response_this_build_cant_read_is_still_a_response() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    store.insert_proposal(&fixtures::proposal("p"), &"k".into()).unwrap();
    lock(&store.writer)
        .execute(
            "UPDATE proposal_revisions SET response = '{\"kind\":\"chose\",\"picked\":\"B\"}', response_request = 'r0'",
            [],
        )
        .unwrap();
    let choice = Response::Chose(Choice { chosen: vec![OptionPlace(1)], ..answered() });
    let request = ClientRequestId::from("r1");
    let told = |_: &Proposal, _: &Response| Prompt::new("I chose B");
    let keep = AnswerToKeep {
        revision: RevisionNumber::FIRST,
        response: &choice,
        request: &request,
        message: "m1".into(),
        told: &told,
    };

    let read = store.get_proposal(&"p".into()).unwrap();
    let answered = store.answer_proposal(&"p".into(), keep).unwrap();

    assert_eq!(read.current.response, Some(Response::Unknown));
    assert!(matches!(answered, Answering::Otherwise(_)), "not answered again over it");
}

#[test]
fn a_follower_hears_each_proposal_revision_once_even_if_the_call_is_retried() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let mut other = crate::store::tests::idle_session(1);
    other.session.id = "observer".into();
    store.insert_session(&other, None).unwrap();
    store.follow_chat(&other.session.id, &"s".into()).unwrap();
    let proposal = fixtures::proposal("p");
    let (_, told) = store.insert_proposal(&proposal, &"first".into()).unwrap();
    assert_eq!(told.chats.len(), 1);
    let (_, retried) = store.insert_proposal(&proposal, &"first".into()).unwrap();
    assert!(retried.chats.is_empty());
    revise_to(&store, 2);
    let queue = store.queue(&other.session.id).unwrap();
    let notices: Vec<_> = queue.iter().filter_map(|q| protocol::worker::reads::follow_prompt(&q.from)).collect();
    assert_eq!(notices.len(), 2);
    assert_eq!(notices[0]["happened"], "proposed");
    assert_eq!(notices[0]["proposal"], "roundhouse://proposal/p");
    assert_eq!(notices[0]["revision"], 1);
    assert_eq!(notices[1]["revision"], 2);
    assert_eq!(notices[1]["title"], "Revision 2");
}

#[test]
fn an_answer_taken_back_during_a_page_does_not_change_the_rows_under_its_reference() {
    let dir = tempfile::tempdir().unwrap();
    let store = std::sync::Arc::new(store_with_session(dir.path()));
    let (proposal, _) = made(store.insert_proposal(&fixtures::proposal("p"), &"k".into()).unwrap().0);
    let response = Response::Chose(Choice { chosen: vec![OptionPlace(0)], ..answered() });
    let answer = AnswerToKeep {
        revision: RevisionNumber::FIRST,
        response: &response,
        request: &"reply".into(),
        message: "message".into(),
        told: &|_, _| Prompt::new("I chose A"),
    };
    let Answering::Kept { proposal: kept, .. } = store.answer_proposal(&proposal.id, answer).unwrap() else { panic!() };

    // As the reader takes the version, commit a real unqueue on the other connection before it reads the answer.
    let writer = std::sync::Arc::downgrade(&store);
    let chat = proposal.session_id.clone();
    {
        let reader = lock(&store.reader);
        reader
            .create_scalar_function("take_back", 1, rusqlite::functions::FunctionFlags::SQLITE_UTF8, move |ctx| {
                writer.upgrade().unwrap().unqueue_prompt(&chat, &"message".into()).unwrap();
                ctx.get::<i64>(0)
            })
            .unwrap();
        reader
            .execute_batch(
                "CREATE TEMP VIEW proposals AS SELECT id, session_id, take_back(rev) AS rev FROM main.proposals",
            )
            .unwrap();
    }
    let page = store.read_revisions(&proposal.id, RevisionNumber::FIRST, 1).unwrap();
    lock(&store.reader).execute_batch("DROP VIEW temp.proposals").unwrap();

    assert_eq!(page.proposal, (&kept).into());
    assert_eq!(page.items, [kept.current]);
    let now = store.get_proposal(&proposal.id).unwrap();
    assert_ne!(page.proposal.rev, now.rev);
    assert_eq!(now.current.response, None);
}
