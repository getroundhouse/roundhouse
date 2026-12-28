use protocol::client::listed::SessionRecords;
use protocol::client::proposals::{ProposalRef, RevisionsOutcome};
use protocol::fixtures;
use protocol::model::{AnswerProblem, Choice, OptionPlace, Proposal, Response, RevisionNumber, StoppedBy};
use protocol::prompt::PromptFrom;
use protocol::worker::ReadProposal;
use protocol::worker::sessions::{PromptFailure, WorkerEvent};

use super::super::{Made, Schedule, Store, StoreError, lock};
use super::{AnswerToKeep, NewRevision, Revising};
use crate::scheduling::{Disposition, PromptRecord};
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

fn chose(options: &[u8]) -> Response {
    let chosen = options.iter().map(|option| OptionPlace(*option)).collect();
    Response::Chose(Choice { chosen, note: String::new(), at_ms: 5 })
}

/// Answers `p`, which the prompt `message` tells its agent.
fn answer(
    store: &Store,
    (request, message): (&str, &str),
    revision: RevisionNumber,
    response: &Response,
) -> Result<Proposal, StoreError> {
    let (request, message) = (&request.into(), message.into());
    let keep = AnswerToKeep { revision, response, request, message, told: |_, _| "I chose B".into() };
    store.answer_proposal(&mut Schedule::new("s".into()), &"p".into(), keep)
}

fn queue(store: &Store) -> Vec<PromptRecord> {
    store.saved_session(&"s".into()).unwrap().queue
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
fn a_proposal_is_answered_once_and_its_agent_told_in_the_same_commit() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let (proposed, _) = made(store.insert_proposal(&fixtures::proposal("p"), &"k".into()).unwrap().0);
    let first = RevisionNumber::FIRST;

    let kept = answer(&store, ("r1", "m1"), first, &chose(&[1])).unwrap();
    let again = answer(&store, ("r1", "m2"), first, &chose(&[1])).unwrap();
    let otherwise = answer(&store, ("r2", "m3"), first, &chose(&[0]));

    assert_eq!(kept.current.response, Some(chose(&[1])));
    assert_eq!(again, kept, "the same request");
    assert!(matches!(otherwise, Err(StoreError::Answer(AnswerProblem::Answered))), "{otherwise:?}");
    assert_eq!(store.get_proposal(&"p".into()).unwrap(), kept);
    assert!(kept.rev > proposed.rev, "the feed tells clients of it");
    let [told] = queue(&store).try_into().unwrap();
    assert_eq!((told.id.as_str(), told.prompt.text.as_str()), ("m1", "I chose B"));
    assert_eq!(told.disposition, Disposition::Pending, "it goes at once");
    assert_eq!(told.from, PromptFrom::ProposalResponse { by: None, proposal: "p".into(), revision: first });
}

/// Nobody can say whether its agent has one the hub couldn't confirm.
#[test]
fn an_answer_is_taken_back_only_once_its_agent_cant_have_it() {
    type Ends = fn(&Store);
    let ends: [(&str, Ends, bool); 6] = [
        (
            "refused",
            |store| {
                let failure = PromptFailure::Rejected("too long".into());
                store.hears("s", WorkerEvent::PromptFailed { prompt: "m1".into(), failure });
            },
            true,
        ),
        ("stopped", |store| drop(store.stops("s")), true),
        ("closed", |store| drop(store.closes("s", true)), true),
        (
            "stopped on its way",
            |store| {
                store.hands_over("s", &"m1".into());
                store.stops("s");
            },
            false,
        ),
        (
            "stopped on its way, then blocked",
            |store| {
                store.hands_over("s", &"m1".into());
                store.stops("s");
                store.hears("s", WorkerEvent::PromptBlocked { prompt: "m1".into() });
                store.hears("s", WorkerEvent::Stopped);
            },
            true,
        ),
        (
            "unconfirmed",
            |store| {
                let failure = PromptFailure::Unconfirmed("the agent exited".into());
                store.hears("s", WorkerEvent::PromptFailed { prompt: "m1".into(), failure });
            },
            false,
        ),
    ];
    for (end, ends, taken_back) in ends {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_session(dir.path());
        store.insert_proposal(&fixtures::proposal("p"), &"k".into()).unwrap();
        revise_to(&store, 2);
        let two = RevisionNumber(2);
        let kept = answer(&store, ("r1", "m1"), two, &chose(&[1])).unwrap();

        ends(&store);

        let now = store.get_proposal(&"p".into()).unwrap();
        assert_eq!(now.current.response.is_none(), taken_back, "{end}");
        let read = ReadProposal { id: now.id.clone(), revision: Some(two) };
        let read = |chat: &str| store.proposal_for_agent(&chat.into(), read.clone()).unwrap().1;
        assert_eq!(read("s"), taken_back.then(|| chose(&[1])), "{end}");
        assert_eq!(read("other"), None, "{end}");
        if taken_back {
            assert!(now.rev > kept.rev, "{end}: the feed tells clients of it");
            store.closes("s", false);
            answer(&store, ("r1", "m2"), two, &chose(&[1])).expect("the same request answers it afresh");
            assert_eq!(read("s"), None, "{end}");
        }
    }
}

/// A chat's list stays as small however often its proposals are revised.
#[test]
fn only_a_proposals_newest_revision_is_listed_in_full() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let (first, _) = made(store.insert_proposal(&fixtures::proposal("p"), &"k".into()).unwrap().0);

    revise_to(&store, 5);

    let listed = store.list_session_records(&"s".into()).unwrap().proposals;
    let newest = &listed[0];
    assert_eq!((newest.current.number, newest.current.proposed.title.as_str()), (RevisionNumber(5), "Revision 5"));
    assert!(newest.rev > first.rev, "the feed's copy is newer");
    assert_eq!(newest.revisions.first(), Some(&first.current.summary()));
    assert_eq!(newest.revisions.len(), 5);
}

#[test]
fn only_the_newest_revision_can_be_answered() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    store.insert_proposal(&fixtures::proposal("p"), &"k".into()).unwrap();
    revise_to(&store, 2);
    let answer = |revision| answer(&store, ("r1", "m1"), revision, &chose(&[1]));

    let revised = answer(RevisionNumber::FIRST);
    let unwritten = answer(RevisionNumber(3));
    let kept = answer(RevisionNumber(2)).unwrap();

    let newest = AnswerProblem::Revised { newest: RevisionNumber(2) };
    assert!(matches!(revised, Err(StoreError::Answer(problem)) if problem == newest));
    assert!(matches!(unwritten, Err(StoreError::NotFound { .. })));
    assert_eq!(kept.current.response, Some(chose(&[1])));
    let read = ReadProposal { id: "p".into(), revision: Some(RevisionNumber::FIRST) };
    let earlier = store.proposal_for_agent(&"s".into(), read).unwrap().0.revision.unwrap();
    assert_eq!(earlier.response, None, "the one before is left as it was");
    assert_eq!(queue(&store).len(), 1);
}

/// Checked in the commit that would keep it, so an answer checked against an older copy isn't kept unchecked.
#[test]
fn an_answer_that_doesnt_fit_the_revision_is_refused_and_nothing_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    store.insert_proposal(&fixtures::proposal("p"), &"k".into()).unwrap();

    let refused = answer(&store, ("r1", "m1"), RevisionNumber::FIRST, &chose(&[1, 0]));

    let two_picks = StoreError::Answer(AnswerProblem::Unchosen { questions: 1 });
    assert_eq!(refused.unwrap_err().to_string(), two_picks.to_string());
    assert_eq!(store.get_proposal(&"p".into()).unwrap().current.response, None);
    assert!(queue(&store).is_empty());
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

    let read = store.get_proposal(&"p".into()).unwrap();
    let answered = answer(&store, ("r1", "m1"), RevisionNumber::FIRST, &chose(&[1]));

    assert_eq!(read.current.response, Some(Response::Unknown));
    assert!(matches!(answered, Err(StoreError::Answer(AnswerProblem::Answered))), "not answered again over it");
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
    let news = store.news_in("observer");
    let notices: Vec<_> = news.iter().filter_map(|q| protocol::worker::reads::follow_prompt(&q.from)).collect();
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
    let kept = answer(&store, ("reply", "message"), RevisionNumber::FIRST, &chose(&[0])).unwrap();
    revise_to(&store, 2);
    let pinned = ProposalRef::from(&store.get_proposal(&proposal.id).unwrap());

    // As the reader takes the version, a real Stop commits on the other connection before it reads the answer.
    let writer = std::sync::Arc::downgrade(&store);
    {
        let reader = lock(&store.reader);
        reader
            .create_scalar_function("take_back", 1, rusqlite::functions::FunctionFlags::SQLITE_UTF8, move |ctx| {
                let mut chat = Schedule::new("s".into());
                writer.upgrade().unwrap().stop_session(&mut chat, StoppedBy::Person, false).unwrap();
                ctx.get::<i64>(0)
            })
            .unwrap();
        reader
            .execute_batch(
                "CREATE TEMP VIEW proposals AS SELECT id, session_id, take_back(rev) AS rev FROM main.proposals",
            )
            .unwrap();
    }
    let answer = store.read_revisions(&pinned, RevisionNumber::FIRST, 1).unwrap();
    lock(&store.reader).execute_batch("DROP VIEW temp.proposals").unwrap();

    let RevisionsOutcome::Found(page) = answer else { panic!("{answer:?}") };
    assert_eq!(page.proposal, pinned);
    assert_eq!(page.items, [kept.current]);
    let now = store.get_proposal(&proposal.id).unwrap();
    assert_eq!(page.proposal.number, now.current.number);
    assert_ne!(page.proposal.rev, now.rev);
    assert_eq!(store.read_revisions(&pinned, page.next.unwrap(), 1).unwrap(), RevisionsOutcome::Changed((&now).into()));
    let read = ReadProposal { id: proposal.id, revision: Some(RevisionNumber::FIRST) };
    assert!(store.proposal_for_agent(&"s".into(), read).unwrap().0.revision.unwrap().response.is_none());
}
