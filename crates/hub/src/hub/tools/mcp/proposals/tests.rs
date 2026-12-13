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

    let text = describe(&proposal, None);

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
    let plain = describe(&proposal, None);
    proposal.current.response = answered("Keep it small.");
    let noted = describe(&proposal, None);

    assert_eq!(plain["answers"][0]["letter"], "B");
    assert_eq!(plain["answers"][0]["label"], "In each client");
    assert!(plain.get("note").is_none());
    assert_eq!(noted["note"], "Keep it small.");
    let round = protocol::model::Round { note: "Could the board own it?".into(), at_ms: 0 };
    proposal.current.response = Some(protocol::model::Response::AnotherRound(round));
    let again = describe(&proposal, None);
    assert_eq!(again["status"], "another_round");
    assert_eq!(again["note"], "Could the board own it?");
    proposal.current.response = Some(protocol::model::Response::Unknown);
    let newer = describe(&proposal, None);
    assert_eq!(newer["status"], "responded");
}

#[test]
fn a_withdrawn_proposal_read_back_says_so() {
    let mut proposal = fixtures::proposal("p1");
    let why = "Dispatch decides where holds live now.";
    proposal.withdrawn = Some(protocol::model::Withdrawal { why: why.into(), call: None, at_ms: 0 });

    let text = describe(&proposal, None);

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

    let newest = describe(&proposal, None);
    let earlier = describe(&proposal, Some(&first.current));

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

    let newest = describe(&proposal, None);

    assert_eq!(newest["status"], "waiting");
    assert_eq!(newest["previous_response"]["revision"], 1);
    assert_eq!(newest["previous_response"]["kind"], "answered");
}
