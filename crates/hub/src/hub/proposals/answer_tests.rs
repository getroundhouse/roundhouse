use protocol::client::proposals::ProposalAnswer;
use protocol::client::{ErrorCode, HubNotice};
use protocol::model::{OptionPlace, Proposal, RevisionNumber};

use super::answers::told;
use super::tests::asking;
use crate::hub::stand_in_workers::hub_with_stand_in_workers;
use crate::hub::tests::hub_in;

fn answer(request: &str, chosen: u8, note: &str) -> ProposalAnswer {
    ProposalAnswer {
        id: "p".into(),
        revision: RevisionNumber::FIRST,
        chosen: vec![OptionPlace(chosen)],
        note: note.into(),
        client_request_id: request.into(),
    }
}

#[tokio::test]
async fn an_answer_is_kept_once_and_the_feed_is_told() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _asked) = hub_with_stand_in_workers(dir.path());
    let made = hub.propose(&"w".into(), "s".into(), asking("k")).await.unwrap().proposal;
    let answer = |request, chosen| answer(request, chosen, "  Keep it small ");
    let answer = |request, chosen| ProposalAnswer { id: made.id.clone(), ..answer(request, chosen) };
    let mut feed = hub.subscribe_feed();

    let answered = hub.answer_proposal(answer("r1", 1)).await.unwrap();
    let again = hub.answer_proposal(answer("r1", 1)).await.unwrap();
    let otherwise = hub.answer_proposal(answer("r2", 0)).await.unwrap_err();

    let kept = answered.current.choice().cloned().unwrap();
    assert_eq!((kept.chosen, kept.note.as_str()), (vec![OptionPlace(1)], "Keep it small"));
    assert_eq!(again, answered, "the same request reads it back");
    assert_eq!(otherwise.code, ErrorCode::Conflict, "another answer is refused");
    let told = waiting::task::for_signal("proposal answer notice", async {
        loop {
            if let Ok(HubNotice::Proposal(proposal)) = feed.recv().await.map(std::sync::Arc::unwrap_or_clone) {
                return proposal;
            }
        }
    });
    assert_eq!(told.await, answered);
    assert_eq!(hub.related_records("s".into()).await.unwrap().proposals, [answered]);
}

#[tokio::test]
async fn an_answer_that_doesnt_choose_one_of_the_options_is_refused_and_nothing_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let made = hub.propose(&"w".into(), "s".into(), asking("k")).await.unwrap().proposal;

    let refused = hub.answer_proposal(ProposalAnswer { id: made.id.clone(), ..answer("r", 2, "") }).await.unwrap_err();

    assert_eq!(refused.code, ErrorCode::InvalidRequest);
    assert!(refused.message.contains("has no such option"), "{}", refused.message);
    assert_eq!(hub.related_records("s".into()).await.unwrap().proposals[0].current.response, None);
}

#[tokio::test]
async fn the_agent_is_told_what_was_chosen_and_where_the_note_is() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let made = hub.propose(&"w".into(), "s".into(), asking("k")).await.unwrap().proposal;
    let id = made.id.clone();
    let answered = |note: &str| -> Proposal {
        let mut proposal = made.clone();
        let choice = protocol::model::Choice { chosen: vec![OptionPlace(1)], note: note.into(), at_ms: 0 };
        proposal.current.response = Some(protocol::model::Response::Chose(choice));
        proposal
    };
    let said = |proposal: Proposal| told(&proposal, proposal.current.response.as_ref().unwrap());

    assert_eq!(
        said(answered("")),
        format!("I chose B, In each client, in your proposal \"Search\" (roundhouse://proposal/{id}).")
    );
    assert!(said(answered("Small")).ends_with("I wrote a note with it, which get_proposal reads."));
    assert!(!said(answered("Small")).contains("Small"), "the note isn't in the prompt");
}

#[tokio::test]
async fn one_note_uses_the_reply_for_the_revision_without_asking_for_another() {
    use protocol::client::proposals::ProposalReply;
    use protocol::model::ProposalPart;

    let dir = tempfile::tempdir().unwrap();
    let (hub, _asked) = hub_with_stand_in_workers(dir.path());
    let made = hub.propose(&"w".into(), "s".into(), asking("k")).await.unwrap().proposal;
    let reply = ProposalReply {
        id: made.id.clone(),
        revision: made.current.number,
        answers: vec![ProposalPart::Undecided],
        note: "Let's talk.".into(),
        client_request_id: "once".into(),
    };
    let empty = ProposalReply { note: " ".into(), client_request_id: "empty".into(), ..reply.clone() };
    assert_eq!(hub.reply_to_proposal(empty).await.unwrap_err().code, ErrorCode::InvalidRequest);
    let replied = hub.reply_to_proposal(reply.clone()).await.unwrap();
    assert_eq!(hub.reply_to_proposal(reply).await.unwrap(), replied);
    let other = ProposalAnswer { id: made.id, ..answer("later", 1, "") };
    assert_eq!(hub.answer_proposal(other).await.unwrap_err().code, ErrorCode::Conflict);
    let message = told(&replied, replied.current.response.as_ref().unwrap());
    assert!(message.contains("without answering any questions"), "{message}");
    assert!(!message.contains("revise_proposal"));
    assert_eq!(hub.related_records("s".into()).await.unwrap().proposals, [replied]);
}

#[test]
fn a_mixed_reply_names_the_questions_and_leaves_the_writing_on_the_revision() {
    use protocol::model::{ProposalPart, ProposalResponse, Response};
    let mut proposal = protocol::fixtures::proposal("p");
    let questions = &mut proposal.current.proposed.questions;
    for name in ["Schedule", "Recipients"] {
        questions.push(protocol::model::ProposalQuestion { header: name.into(), ..questions[0].clone() });
    }
    let response = Response::Replied(ProposalResponse {
        by: None,
        answers: vec![
            ProposalPart::Chosen { place: OptionPlace(0) },
            ProposalPart::Written { text: "Weekdays".into() },
            ProposalPart::Undecided,
        ],
        note: "Almost ready".into(),
        at_ms: 0,
    });
    let message = told(&proposal, &response);
    for part in
        ["On the hub", "Schedule", "my own answer", "Recipients", "undecided", "note", "get_proposal for revision 1"]
    {
        assert!(message.contains(part), "{message}");
    }
    assert!(!message.contains("Weekdays") && !message.contains("Almost ready"));
}
