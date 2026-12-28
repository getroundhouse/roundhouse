use protocol::attachment::{Attachment, MediaType};
use protocol::client::proposals::{ProposalAnotherRound, ProposalAnswer};
use protocol::client::{ClientRequest, ClientResponse, HubNotice};
use protocol::event::LinkedImage;
use protocol::model::{
    Choice, ChosenOption, OptionLetter, OptionPlace, Proposal, ProposalOption, ProposalQuestion, ProposalRevision,
    Proposed, Recommendation, Response, ResponseSummary, Rev, RevisionNumber, RevisionSummary, Round, Withdrawal,
};

use super::keeps_its_form;

const PROPOSED: &str = r#"{"title":"Search","context":"Why","questions":[{"header":"Index","text":"Where?","details":"","options":[{"label":"Hub","description":"One","body":"**b**"},{"label":"Client","description":"","body":""}],"recommended":{"option":0,"why":"Fewer"}}]}"#;

fn proposed() -> Proposed {
    let option = |label: &str, description: &str, body: &str| ProposalOption {
        label: label.into(),
        description: description.into(),
        body: body.into(),
        letter: None,
    };
    let question = ProposalQuestion {
        header: "Index".into(),
        text: "Where?".into(),
        details: String::new(),
        options: vec![option("Hub", "One", "**b**"), option("Client", "", "")],
        recommended: Some(Recommendation { option: OptionPlace(0), why: "Fewer".into() }),
    };
    Proposed { title: "Search".into(), context: "Why".into(), questions: vec![question] }
}

fn revision() -> (ProposalRevision, String) {
    let revision = ProposalRevision {
        number: RevisionNumber::FIRST,
        changed: String::new(),
        call: Some("toolu_1".into()),
        proposed: proposed(),
        made_at_ms: 1,
        response: None,
        images: Vec::new(),
    };
    (revision, format!(r#"{{"number":1,"call":"toolu_1","proposed":{PROPOSED},"made_at_ms":1}}"#))
}

fn proposal() -> (Proposal, String) {
    let (current, revision_form) = revision();
    let proposal = Proposal {
        id: "p".into(),
        workspace_id: "w".into(),
        session_id: "s".into(),
        current,
        revisions: Vec::new(),
        withdrawn: None,
        created_at_ms: 1,
        rev: Rev::new(2),
    };
    let form =
        format!(r#""id":"p","workspace_id":"w","session_id":"s","current":{revision_form},"created_at_ms":1,"rev":2"#);
    (proposal, form)
}

#[test]
fn the_images_a_proposal_points_to_keep_their_form() {
    let attachment = Attachment { id: "a1".into(), name: "flow.svg".into(), media_type: MediaType::Svg, size_bytes: 6 };
    let images = vec![LinkedImage { address: "docs/flow.svg".into(), attachment }];
    let image = r#"{"address":"docs/flow.svg","attachment":{"id":"a1","name":"flow.svg","media_type":"image/svg+xml","size_bytes":6}}"#;
    let (revision, _) = revision();
    let revision = ProposalRevision { images, ..revision };

    keeps_its_form(
        &revision,
        &format!(r#"{{"number":1,"call":"toolu_1","proposed":{PROPOSED},"made_at_ms":1,"images":[{image}]}}"#),
    );
}

#[test]
fn a_proposal_written_without_what_can_be_left_out_reads_with_it_empty() {
    let written = r#"{"title":"T","questions":[{"header":"H","text":"Q","options":[{"label":"A"},{"label":"B"}]}]}"#;

    let read: Proposed = serde_json::from_str(written).unwrap();

    let question = &read.questions[0];
    assert_eq!((read.context.as_str(), question.details.as_str()), ("", ""));
    assert_eq!((question.options[1].description.as_str(), question.options[1].body.as_str()), ("", ""));
    assert_eq!(question.recommended, None);
}

#[test]
fn the_notice_of_a_proposal_keeps_its_form() {
    let (proposal, form) = proposal();

    keeps_its_form(&HubNotice::Proposal(proposal), &format!(r#"{{"notice":"proposal",{form}}}"#));
}

#[test]
fn a_partial_reply_has_its_own_method() {
    use protocol::client::proposals::ProposalReply;
    use protocol::model::ProposalPart;
    keeps_its_form(
        &ClientRequest::ProposalReply(ProposalReply {
            id: "p".into(),
            revision: RevisionNumber::FIRST,
            answers: vec![ProposalPart::Undecided, ProposalPart::Written { text: "Other".into() }],
            note: "One left".into(),
            client_request_id: "r".into(),
        }),
        r#"{"method":"proposal_reply","id":"p","revision":1,"answers":[{"kind":"undecided"},{"kind":"written","text":"Other"}],"note":"One left","client_request_id":"r"}"#,
    );
}

#[test]
fn answering_a_proposal_and_the_answered_proposal_keep_their_form() {
    let answer = ProposalAnswer {
        id: "p".into(),
        revision: RevisionNumber::FIRST,
        chosen: vec![OptionPlace(1)],
        note: "Keep it small".into(),
        client_request_id: "r".into(),
    };
    keeps_its_form(
        &ClientRequest::ProposalAnswer(answer),
        r#"{"method":"proposal_answer","id":"p","revision":1,"chosen":[1],"note":"Keep it small","client_request_id":"r"}"#,
    );

    let (proposal, form) = proposal();
    let answered = Choice { chosen: vec![OptionPlace(1)], note: String::new(), at_ms: 3 };
    let proposal = Proposal {
        current: ProposalRevision { response: Some(Response::Chose(answered)), ..proposal.current },
        ..proposal
    };
    let form =
        form.replace(r#""made_at_ms":1}"#, r#""made_at_ms":1,"response":{"kind":"chose","chosen":[1],"at_ms":3}}"#);
    keeps_its_form(&ClientResponse::Proposal(proposal), &format!(r#"{{"result":"proposal",{form}}}"#));
}

#[test]
fn another_round_and_its_response_keep_their_form() {
    let round = ProposalAnotherRound {
        id: "p".into(),
        revision: RevisionNumber::FIRST,
        note: "None of these".into(),
        client_request_id: "r".into(),
    };
    keeps_its_form(
        &ClientRequest::ProposalAnotherRound(round),
        r#"{"method":"proposal_another_round","id":"p","revision":1,"note":"None of these","client_request_id":"r"}"#,
    );
    keeps_its_form(
        &Response::AnotherRound(Round { note: "None of these".into(), at_ms: 3 }),
        r#"{"kind":"another_round","note":"None of these","at_ms":3}"#,
    );
    keeps_its_form(
        &ResponseSummary::AnotherRound { note: "None of".into(), at_ms: 3 },
        r#"{"kind":"another_round","note":"None of","at_ms":3}"#,
    );
}

#[test]
fn a_withdrawn_proposal_keeps_its_form() {
    let (proposal, form) = proposal();
    let withdrawn = Withdrawal { why: "Decided".into(), call: Some("toolu_3".into()), at_ms: 4 };
    let proposal = Proposal { withdrawn: Some(withdrawn), ..proposal };
    let form = form.replace(
        r#","created_at_ms":1"#,
        r#","withdrawn":{"why":"Decided","call":"toolu_3","at_ms":4},"created_at_ms":1"#,
    );
    keeps_its_form(&proposal, &format!("{{{form}}}"));
}

/// A client from before a kind of response a newer hub keeps reads the revision as responded to, rather than refusing
/// the proposal, or showing it as waiting.
#[test]
fn a_kind_of_response_from_a_newer_hub_reads_as_unknown() {
    let newer = r#"{"kind":"later","note":"Not yet","at_ms":3}"#;

    assert_eq!(serde_json::from_str::<Response>(newer).unwrap(), Response::Unknown);
}

#[test]
fn a_proposals_revisions_keep_their_form_whole_and_in_short() {
    let mut proposed = proposed();
    proposed.questions[0].options[1].letter = OptionLetter::read("C");
    let written = PROPOSED.replace(r#""body":""}"#, r#""body":"","letter":"C"}"#);

    let (first, _) = revision();
    let second = ProposalRevision {
        number: RevisionNumber(2),
        changed: "Dropped B".into(),
        call: Some("toolu_2".into()),
        proposed,
        made_at_ms: 2,
        ..first.clone()
    };
    keeps_its_form(
        &second,
        &format!(r#"{{"number":2,"changed":"Dropped B","call":"toolu_2","proposed":{written},"made_at_ms":2}}"#),
    );

    let chose = ResponseSummary::Chose {
        chosen: vec![ChosenOption {
            header: "Index".into(),
            letter: OptionLetter::read("A").unwrap(),
            label: "Hub".into(),
        }],
        note: "None of".into(),
        at_ms: 3,
    };
    let summaries = [
        RevisionSummary {
            number: RevisionNumber::FIRST,
            call: Some("toolu_1".into()),
            made_at_ms: 1,
            response: Some(chose),
        },
        RevisionSummary { number: RevisionNumber(2), call: None, made_at_ms: 2, response: None },
    ];
    keeps_its_form(
        &summaries,
        r#"[{"number":1,"call":"toolu_1","made_at_ms":1,"response":{"kind":"chose","chosen":[{"header":"Index","letter":"A","label":"Hub"}],"note":"None of","at_ms":3}},{"number":2,"made_at_ms":2}]"#,
    );
}

#[test]
fn an_options_letter_is_one_from_a_to_z() {
    let read = |letter: &str| serde_json::from_str::<OptionLetter>(&format!("{letter:?}")).ok();

    assert_eq!(read("c"), OptionLetter::read("C"));
    assert_eq!((read("CC"), read("1")), (None, None));
}
