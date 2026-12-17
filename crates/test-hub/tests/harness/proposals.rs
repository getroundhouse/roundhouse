use std::num::NonZeroU32;
use std::time::Duration;

use client_core::{ClientError, Connection, Hub, Introduction, Subscription, SubscriptionItem};
use protocol::attachment::{Attachment, MediaType};
use protocol::client::listed::Listed;
use protocol::client::proposals::{
    History, PageLimit, ProposalRef, ProposalReply, ProposalRevisionsRead, RevisionsOutcome,
};
use protocol::client::queue::SessionUnqueue;
use protocol::client::{ApiError, ClientRequest, ErrorCode, HubNotice};
use protocol::event::LinkedImage;
use protocol::model::{
    OptionLetter, OptionPlace, Proposal, ProposalPart, ProposalResponse, ProposalRevision, Response, RevisionNumber,
    Seq, SessionStatus,
};
use test_hub::TestHub;

const WAIT: Duration = Duration::from_secs(5);
const ONE: PageLimit = PageLimit { items: NonZeroU32::MIN, bytes: NonZeroU32::MAX };

#[test]
fn history_keeps_the_recorded_reply_and_invalidates_the_next_page_when_a_reply_is_taken_back() {
    let hub = TestHub::new();
    let (proposal, first) = seed(&hub);
    let observer = hub.connect("observer").unwrap();
    let feed = observer.follow_session(&proposal.session_id, Seq::default()).unwrap();
    let SubscriptionItem::Listed(listed) = feed.items.recv_timeout(WAIT).unwrap() else { panic!() };
    let Listed::Session(listed) = *listed else { panic!() };
    assert_eq!(listed.proposals, std::slice::from_ref(&proposal));
    let original = &listed.proposals[0];

    check_six(&hub, &observer, original, &first);
    let asked = hub.asked();
    let connect = || hub.connector_with_seven()(&Introduction::from("reader")).unwrap();
    let reader = Hub::caught_up_on(&connect());
    let read = |at: &Proposal, from| reader.proposal_revisions(at, from, ONE).wait().unwrap();
    let RevisionsOutcome::Found(page) = read(original, RevisionNumber::FIRST) else { panic!() };
    assert_eq!(page.items, [first]);
    assert_eq!(page.proposal, ProposalRef::from(original));
    assert_eq!(page.session_id, original.session_id);
    let next = page.next.unwrap();
    assert_eq!(next, RevisionNumber(2));
    assert_eq!(asked.count("attachment_read"), 0);
    check_image(&hub, &observer, &reader, original, &page);
    let answered = reply(&hub, &observer, &feed, original);
    assert_eq!(read(original, next), RevisionsOutcome::Changed(ProposalRef::from(&answered)));
    assert_eq!(
        read(&answered, RevisionNumber::FIRST),
        RevisionsOutcome::Found(History { proposal: ProposalRef::from(&answered), ..page })
    );

    let pending = reader.proposal_revisions(&answered, next, ONE);
    reader.commands().finished().recv_timeout(WAIT).unwrap();
    reader.carry_on_to(&connect());
    assert!(matches!(pending.wait(), Err(ClientError::Disconnected)));
    let session = hub.session(&answered.session_id).unwrap();
    let queued = session.queued[0].client_msg_id.clone();
    observer.call(SessionUnqueue { id: session.id, client_msg_id: queued }).unwrap();
    let reopened = changed(&feed);
    assert_eq!(reopened.current, proposal.current);
    let now = ProposalRef::from(&reopened);
    assert_eq!(now.number, answered.current.number);
    assert_ne!(now.rev, answered.rev);
    assert_eq!(read(&answered, next), RevisionsOutcome::Changed(now.clone()));
    assert_eq!(
        read(&reopened, next),
        RevisionsOutcome::Found(History {
            proposal: now,
            session_id: reopened.session_id,
            items: vec![reopened.current],
            next: None
        })
    );
    assert_eq!(asked.count("proposal_revisions_read"), 2);
}

fn check_six(hub: &TestHub, observer: &Connection, reference: &Proposal, first: &ProposalRevision) {
    let old = ProposalRevisionsRead { id: reference.id.clone(), from: RevisionNumber::FIRST, limit: 1 };
    assert_eq!(observer.call(old.clone()).unwrap().revisions, std::slice::from_ref(first));
    hub.wire().refuse(
        |r| matches!(r, ClientRequest::ProposalRevisionsRead(_)),
        ApiError::new(ErrorCode::Unsupported, "history disabled on six"),
    );
    assert!(observer.call(old).unwrap_err().is_unsupported());
    assert_eq!(hub.asked().count("proposal_revisions_read"), 2);
    assert!(
        Hub::caught_up_on(observer)
            .proposal_revisions(reference, RevisionNumber::FIRST, ONE)
            .wait()
            .unwrap_err()
            .is_unsupported()
    );
}

fn seed(hub: &TestHub) -> (Proposal, ProposalRevision) {
    let mut proposal = protocol::fixtures::proposal("index");
    proposal.workspace_id = hub.workspace(&hub.project("search"), "results");
    proposal.session_id = hub.chat(&proposal.workspace_id, SessionStatus::Idle, Vec::new());
    hub.update_session(&proposal.session_id, |chat| chat.queue_held = true);
    let by = hub.chat(&proposal.workspace_id, SessionStatus::Idle, Vec::new());
    let mut first = proposal.current.clone();
    first.call = Some("first-call".into());
    first.proposed.context = "![Map](images/map.svg)".into();
    let attachment =
        Attachment { id: "map".into(), name: "map.svg".into(), media_type: MediaType::Svg, size_bytes: 13 };
    hub.attachments().add_from_agent(&proposal.session_id, &attachment, b"<svg id='1'/>".to_vec());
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
    let chat = &page.session_id;
    assert_eq!(hub.attachments().count_in_session(chat), 1);
    assert_eq!(hub.attachments().count_in_session(other), 0);
    assert!(observer.attachment_read(other, id).unwrap_err().is_not_found());
    hub.attachments().add_from_agent(other, &first.images[0].attachment, b"<svg id='2'/>".to_vec());
    let wrong_chat = Proposal { session_id: other.clone(), ..original.clone() };
    let rejected = reader.proposal_revisions(&wrong_chat, RevisionNumber::FIRST, ONE).wait();
    assert!(matches!(rejected, Err(ClientError::Api(_))));
    assert_eq!(observer.attachment_read(chat, id).unwrap(), b"<svg id='1'/>");
    assert_eq!(observer.attachment_read(other, id).unwrap(), b"<svg id='2'/>");
}

fn reply(hub: &TestHub, observer: &Connection, feed: &Subscription, at: &Proposal) -> Proposal {
    let answered = observer
        .call(ProposalReply {
            id: at.id.clone(),
            revision: at.current.number,
            answers: vec![ProposalPart::Undecided],
            note: "Only a note".into(),
            client_request_id: "respond".into(),
        })
        .unwrap();
    assert_eq!(changed(feed), answered);
    assert_eq!(hub.session(&at.session_id).unwrap().queued.len(), 1);
    answered
}

fn changed(feed: &Subscription) -> Proposal {
    loop {
        if let SubscriptionItem::Notice(notice) = feed.items.recv_timeout(WAIT).unwrap()
            && let HubNotice::Proposal(proposal) = *notice
        {
            return proposal;
        }
    }
}
