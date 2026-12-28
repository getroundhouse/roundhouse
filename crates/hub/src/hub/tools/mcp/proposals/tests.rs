use protocol::fixtures;
use protocol::model::{Choice, OptionPlace, Proposal, ProposalRevision, Recommendation, Response, RevisionNumber};
use serde_json::{Map, Value, json};

use super::*;

fn arguments(arguments: &Value) -> Map<String, Value> {
    json!({ "name": PROPOSE, "arguments": arguments }).as_object().unwrap().clone()
}

fn written(recommended: &Value) -> Value {
    json!({
        "title": "Search",
        "context": "Chats get long.",
        "questions": [{
            "header": "Index",
            "question": "Where does the index live?",
            "options": [
                { "label": "On the hub", "description": "One index", "body": "The hub keeps it." },
                { "label": "In each client", "description": "Kept apart", "body": "Each client keeps its own index." },
            ],
            "recommended": recommended,
            "why": "Every client shows the same.",
        }],
    })
}

#[test]
fn a_recommendation_is_read_by_its_letter_in_either_case() {
    let read = proposed(&arguments(&written(&json!("a")))).unwrap();

    let question = &read.questions[0];
    assert_eq!(
        question.recommended,
        Some(Recommendation { option: OptionPlace(0), why: "Every client shows the same.".into() })
    );
    assert_eq!((question.options[1].label.as_str(), read.context.as_str()), ("In each client", "Chats get long."));
}

#[test]
fn what_doesnt_fit_the_schema_is_refused_saying_why() {
    let mut extra = written(&Value::Null);
    extra["questions"][0]["colour"] = json!("red");
    let mut lettered = written(&Value::Null);
    lettered["questions"][0]["options"][1]["letter"] = json!("C");

    let not_a_letter = proposed(&arguments(&written(&json!("first")))).unwrap_err();
    let not_an_option = proposed(&arguments(&written(&json!("C")))).unwrap_err();
    let unknown = proposed(&arguments(&extra)).unwrap_err();
    let none = proposed(&arguments(&Value::Null)).unwrap_err();
    let named = proposed(&arguments(&lettered)).unwrap_err();

    assert!(not_a_letter.contains("question 1") && not_a_letter.contains("\"first\""), "{not_a_letter}");
    assert!(not_an_option.contains("recommends option C, which it doesn't have"), "{not_an_option}");
    assert!(unknown.contains("colour"), "{unknown}");
    assert!(none.contains("don't fit"), "{none}");
    assert!(named.contains("only revise_proposal takes"), "{named}");
}

/// One such is the `toolSummary` `agy` adds to every tool's arguments.
#[test]
fn an_argument_a_cli_adds_at_the_top_is_ignored() {
    let mut added = written(&Value::Null);
    added["toolSummary"] = json!("Proposing where the index lives");

    assert!(proposed(&arguments(&added)).is_ok());
}

#[test]
fn a_proposal_read_back_says_each_option_by_its_letter_and_what_was_recommended() {
    let mut proposal = fixtures::proposal("p1");
    proposal.current.proposed = proposed(&arguments(&written(&json!("B")))).unwrap();

    let text = describe(&proposal, None, None);

    assert_eq!(text["proposal"], "roundhouse://proposal/p1");
    assert_eq!(text["context"], "Chats get long.");
    let q = &text["questions"][0];
    assert_eq!(q["question"], "Where does the index live?");
    assert_eq!(
        q["options"][0],
        json!({"letter":"A","label":"On the hub","description":"One index","body":"The hub keeps it."})
    );
    assert_eq!(q["recommended"], "B");
    assert_eq!(q["why"], "Every client shows the same.");
    assert_eq!(text["status"], "waiting");
}

/// The prompt says only what was chosen, or that another round is asked for, so the agent reads the note here.
#[test]
fn a_proposal_read_back_once_answered_says_what_was_chosen_and_the_note() {
    let mut proposal = fixtures::proposal("p1");
    let answered = |note: &str| {
        let choice =
            protocol::model::Choice { chosen: vec![protocol::model::OptionPlace(1)], note: note.into(), at_ms: 0 };
        Some(protocol::model::Response::Chose(choice))
    };
    proposal.current.response = answered("");
    let plain = describe(&proposal, None, None);
    proposal.current.response = answered("Keep it small.");
    let noted = describe(&proposal, None, None);

    assert_eq!(plain["answers"][0]["letter"], "B");
    assert_eq!(plain["answers"][0]["label"], "In each client");
    assert!(plain.get("note").is_none());
    assert_eq!(noted["note"], "Keep it small.");
    let round = protocol::model::Round { note: "Could the board own it?".into(), at_ms: 0 };
    proposal.current.response = Some(protocol::model::Response::AnotherRound(round));
    let again = describe(&proposal, None, None);
    assert_eq!(again["status"], "another_round");
    assert_eq!(again["note"], "Could the board own it?");
    proposal.current.response = Some(protocol::model::Response::Unknown);
    let newer = describe(&proposal, None, None);
    assert_eq!(newer["status"], "responded");
}

#[test]
fn a_withdrawn_proposal_read_back_says_so() {
    let mut proposal = fixtures::proposal("p1");
    let why = "Dispatch decides where holds live now.";
    proposal.withdrawn = Some(protocol::model::Withdrawal { why: why.into(), call: None, at_ms: 0 });

    let text = describe(&proposal, None, None);

    assert_eq!(text["status"], "withdrawn");
    assert_eq!(text["why"], why);
}

/// One revised before the person answered says they didn't.
#[test]
fn a_revision_read_back_says_which_it_is_and_what_changed() {
    let first = fixtures::proposal("p1");
    let second = protocol::model::ProposalRevision {
        number: protocol::model::RevisionNumber(2),
        changed: "Dropped B.".into(),
        ..first.current.clone()
    };
    let proposal = protocol::model::Proposal { current: second, ..first.clone() };

    let newest = describe(&proposal, None, None);
    let earlier = describe(&proposal, Some(&first.current), None);

    assert_eq!(newest["revision"], 2);
    assert_eq!(newest["changed"], "Dropped B.");
    assert_eq!(newest["status"], "waiting");
    assert_eq!(earlier["revision"], 1);
    assert_eq!(earlier["newest_revision"], 2);
    assert_eq!(earlier["status"], "superseded");
}

/// An answer to the first revision names none, so when it reaches the agent after it revised, reading the newest
/// points it to the revision the person answered, where the note is.
#[test]
fn the_newest_read_back_points_to_an_answer_to_an_earlier_revision() {
    let mut first = fixtures::proposal("p1");
    let choice = Choice { chosen: vec![OptionPlace(1)], note: "Keep it small.".into(), at_ms: 0 };
    first.current.response = Some(Response::Chose(choice));
    let second = ProposalRevision { number: RevisionNumber(2), response: None, ..first.current.clone() };
    let revisions = vec![first.current.summary(), second.summary()];
    let proposal = Proposal { current: second, revisions, ..first };

    let newest = describe(&proposal, None, None);

    assert_eq!(newest["status"], "waiting");
    assert_eq!(newest["previous_response"]["revision"], 1);
    assert_eq!(newest["previous_response"]["kind"], "answered");
}

#[test]
fn replies_keep_the_original_question_numbers_and_only_preview_writing_after_revision() {
    use protocol::model::{ProposalPart, ProposalResponse};
    let mut first = fixtures::proposal("p1").current;
    let questions = &mut first.proposed.questions;
    for header in ["Schedule", "Recipients"] {
        questions.push(protocol::model::ProposalQuestion { header: header.into(), ..questions[0].clone() });
    }
    let text = "Many names. ".repeat(40);
    first.response = Some(Response::Replied(ProposalResponse {
        by: None,
        answers: vec![
            ProposalPart::Chosen { place: OptionPlace(1) },
            ProposalPart::Undecided,
            ProposalPart::Written { text: text.clone() },
        ],
        note: text.clone(),
        at_ms: 0,
    }));
    let mut proposal = fixtures::proposal("p1");
    proposal.current.number = RevisionNumber(2);
    proposal.revisions = vec![first.summary(), proposal.current.summary()];

    let detail = describe(&proposal, Some(&first), None);
    assert_eq!(detail["questions"][2]["number"], 3);
    assert_eq!(detail["status"], "answered");
    assert_eq!(detail["answers"][0]["letter"], "B");
    assert_eq!(detail["answers"][1], json!({"question":3,"header":"Recipients","text":text}));
    assert_eq!(detail["note"], text);

    let missed = first.response.take();
    let reopened = describe(&proposal, Some(&first), missed.as_ref());
    assert_eq!(reopened["status"], "superseded");
    assert!(reopened.get("answers").is_none() && reopened.get("note").is_none());
    assert_eq!(reopened["undelivered_reply"]["answers"], detail["answers"]);
    assert_eq!(reopened["undelivered_reply"]["note"], text);
    let newest = describe(&proposal, None, None);
    let previous = &newest["previous_response"];
    assert_eq!(previous["revision"], 1);
    assert_eq!(previous["answers"][1]["question"], 3);
    assert_eq!(previous["answers"][1]["text"], previous["note"]);
    assert_eq!(previous["note"].as_str().unwrap().chars().count(), 200);
    assert!(newest.get("answers").is_none());
}

#[test]
fn the_same_words_in_a_note_leave_the_question_undecided() {
    use protocol::model::{ProposalPart, ProposalResponse};
    let mut proposal = fixtures::proposal("p1");
    let text = "Only on weekdays.";
    let reply = |answer, note: &str| {
        Some(Response::Replied(ProposalResponse { by: None, answers: vec![answer], note: note.to_owned(), at_ms: 0 }))
    };
    proposal.current.response = reply(ProposalPart::Undecided, text);
    let note = describe(&proposal, None, None);
    assert_eq!(note["status"], "replied");
    assert_eq!(note["note"], text);
    assert_eq!(note["answers"], json!([]));
    proposal.current.response = reply(ProposalPart::Written { text: text.to_owned() }, "");
    let written = describe(&proposal, None, None);
    assert_eq!(written["status"], "answered");
    assert_eq!(written["answers"][0]["text"], text);
    assert!(written.get("note").is_none());
}
