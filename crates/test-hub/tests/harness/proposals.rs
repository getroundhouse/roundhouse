use std::num::NonZeroU32;

use client_core::{Connection, Hub, ListWatch};
use protocol::attachment::{Attachment, MediaType};
use protocol::client::proposals::{History, PageLimit, ProposalRef, ProposalReply, RevisionsOutcome};
use protocol::client::related_records::Snapshot;
use protocol::client::transcripts::TranscriptsClient;
use protocol::event::LinkedImage;
use protocol::model::{
    OptionLetter, OptionPlace, Proposal, ProposalPart, ProposalResponse, ProposalRevision, Response, RevisionNumber,
};
use rrpc::Error;
use test_hub::{BuildAsked, TestHub, Turn, block_on};

const ONE: PageLimit = PageLimit { items: NonZeroU32::MIN, bytes: NonZeroU32::MAX };

#[test]
fn history_keeps_the_recorded_reply_and_invalidates_the_next_page_when_a_reply_is_taken_back() {
    let hub = TestHub::new();
    let (proposal, first) = seed(&hub);
    let observer = hub.connect("observer").unwrap();
    let app = Hub::caught_up_on(&observer);
    let feed = ListWatch::new(app.client::<TranscriptsClient>().related(proposal.chat_id.clone()));
    waiting::thread::wait("proposal list", || feed.fresh().unwrap().is_some());
    let listed = feed.fresh().unwrap().unwrap();
    assert_eq!(listed.proposals, std::slice::from_ref(&proposal));
    let original = &listed.proposals[0];

    let legacy = Hub::caught_up_on(&hub.connector()(&"legacy".into()).unwrap());
    assert!(matches!(legacy.proposal_revisions(original, RevisionNumber::FIRST, ONE), Err(Error::Unsupported)));
    let connect = || hub.connector_with_seven()(&"reader".into()).unwrap();
    let reader = Hub::caught_up_on(&connect());
    let read = |at: &Proposal, from| block_on(reader.proposal_revisions(at, from, ONE).unwrap()).unwrap();
    let RevisionsOutcome::Found(page) = read(original, RevisionNumber::FIRST) else { panic!() };
    assert_eq!(page.items, [first]);
    assert_eq!(page.proposal, ProposalRef::from(original));
    assert_eq!(page.chat_id, original.chat_id);
    let next = page.next.unwrap();
    assert_eq!(next, RevisionNumber(2));
    assert_eq!(hub.asked().count("attachment_read"), 0);
    check_image(&hub, &observer, &reader, original, &page);
    // With no worker, no agent can have the reply before the person takes it back.
    let _starting = hub.hold_worker().of::<BuildAsked>();
    let answered = reply(&observer, &feed, original);
    assert_eq!(read(original, next), RevisionsOutcome::Changed(ProposalRef::from(&answered)));
    let replied = RevisionsOutcome::Found(History {
        proposal: ProposalRef::from(&answered),
        chat_id: answered.chat_id.clone(),
        items: vec![answered.current.clone()],
        next: None,
    });
    assert_eq!(read(&answered, next), replied);

    let held = hub.wire().hold_seven_replies("Proposals.revisions", replied);
    let pending = reader.proposal_revisions(&answered, next, ONE).unwrap();
    assert_eq!(held.held(), 1);
    reader.carry_on_to(&connect());
    held.let_go();
    assert_eq!(block_on(pending), Err(Error::Disconnected));
    assert_eq!(
        read(&answered, RevisionNumber::FIRST),
        RevisionsOutcome::Found(History { proposal: ProposalRef::from(&answered), ..page })
    );
    observer.chat_cancel(&answered.chat_id).unwrap();
    let reopened = changed(&feed, &answered);
    assert_eq!(reopened.current, proposal.current);
    let now = ProposalRef::from(&reopened);
    assert_eq!(now.number, answered.current.number);
    assert_ne!(now.rev, answered.rev);
    assert_eq!(read(&answered, next), RevisionsOutcome::Changed(now.clone()));
    assert_eq!(
        read(&reopened, next),
        RevisionsOutcome::Found(History {
            proposal: now,
            chat_id: reopened.chat_id,
            items: vec![reopened.current],
            next: None
        })
    );
}

fn seed(hub: &TestHub) -> (Proposal, ProposalRevision) {
    let mut proposal = protocol::fixtures::proposal("index");
    proposal.workspace_id = hub.workspace(&hub.project("search"), "results");
    proposal.chat_id = hub.chat(&proposal.workspace_id, Turn::Idle, Vec::new());
    let by = hub.chat(&proposal.workspace_id, Turn::Idle, Vec::new());
    let mut first = proposal.current.clone();
    first.call = Some("first-call".into());
    first.proposed.context = "![Map](images/map.svg)".into();
    let attachment =
        Attachment { id: "map".into(), name: "map.svg".into(), media_type: MediaType::Svg, size_bytes: 13 };
    hub.attachments().add_from_agent(&proposal.chat_id, &attachment, b"<svg id='1'/>".to_vec());
    first.images.push(LinkedImage { address: "images/map.svg".into(), attachment });
    let questions = &mut first.proposed.questions;
    questions[0].options[1].letter = OptionLetter::read("C");
    questions.resize(3, questions[0].clone());
    first.response = Some(Response::Replied(ProposalResponse {
        by: Some(by),
        answers: vec![
            ProposalPart::Chosen { place: OptionPlace(1) },
            ProposalPart::Undecided,
            ProposalPart::Written { text: "Use the same index.".into() },
        ],
        note: "Remember the other callers. ".repeat(24),
        at_ms: 30,
    }));
    proposal.current.number = RevisionNumber(2);
    proposal.current.changed = "One question left.".into();
    proposal.current.made_at_ms = 40;
    let stored = hub.add_proposal_revisions(&proposal, &[first.clone(), proposal.current.clone()]);
    (stored, first)
}

fn check_image(hub: &TestHub, observer: &Connection, reader: &Hub, original: &Proposal, page: &History) {
    let first = &page.items[0];
    let id = &first.images[0].attachment.id;
    let other = first.response.as_ref().unwrap().by().unwrap();
    let chat = &page.chat_id;
    assert_eq!(hub.attachments().count_in_chat(chat), 1);
    assert_eq!(hub.attachments().count_in_chat(other), 0);
    assert!(observer.attachment_read(other, id).unwrap_err().is_not_found());
    hub.attachments().add_from_agent(other, &first.images[0].attachment, b"<svg id='2'/>".to_vec());
    let wrong_chat = Proposal { chat_id: other.clone(), ..original.clone() };
    let rejected = block_on(reader.proposal_revisions(&wrong_chat, RevisionNumber::FIRST, ONE).unwrap());
    assert_eq!(rejected, Err(Error::Malformed));
    assert_eq!(observer.attachment_read(chat, id).unwrap(), b"<svg id='1'/>");
    assert_eq!(observer.attachment_read(other, id).unwrap(), b"<svg id='2'/>");
}

fn reply(observer: &Connection, feed: &ListWatch<Snapshot>, at: &Proposal) -> Proposal {
    let answered = observer
        .call(ProposalReply {
            id: at.id.clone(),
            revision: at.current.number,
            answers: vec![ProposalPart::Undecided],
            note: "Only a note".into(),
            client_request_id: "respond".into(),
        })
        .unwrap();
    assert_eq!(changed(feed, at), answered);
    answered
}

fn changed(feed: &ListWatch<Snapshot>, before: &Proposal) -> Proposal {
    waiting::thread::wait("proposal revision", || {
        feed.fresh().unwrap().is_some_and(|list| list.proposals[0].rev != before.rev)
    });
    feed.fresh().unwrap().unwrap().proposals[0].clone()
}
