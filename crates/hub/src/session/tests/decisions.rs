use protocol::capability::approvals::{AfterDenial, Covers, Decision, Kept, Request, Requests, Rule, RuleEffect};
use protocol::capability::asking::{Question, QuestionAnswer, TypedAnswer};
use protocol::capability::calls::CallKind;
use protocol::capability::{Capabilities, Claimed};
use protocol::client::ErrorCode;
use protocol::fixtures::{approval_request, asking, deny, question, to_run};

use super::super::decisions::refusal;

#[test]
fn a_decision_goes_only_to_a_run_that_takes_it() {
    let rule = Rule {
        covers: Covers::Calls { call: CallKind::Command },
        matching: "Bash".into(),
        effect: RuleEffect::Deny,
        kept: Kept::Project,
        described: None,
    };
    let request = Request { suggested: vec![rule.clone()], ..approval_request("c", to_run("ls")).request };
    let denied = deny(None);
    let refused =
        |decision: &Decision, claims: Option<&Capabilities>| refusal(&request, decision, claims).map(|e| e.code);
    let mut claims = Capabilities::default();

    assert_eq!(refused(&denied, Some(&claims)), Some(ErrorCode::Unsupported), "none claimed");
    claims.approvals.requests = Some(Requests { parts: Vec::new(), kept: Vec::new() });
    assert_eq!(refused(&denied, Some(&claims)), None);
    assert_eq!(refused(&denied, None), Some(ErrorCode::Unsupported), "none said");
    let newer = Decision::Unknown;
    assert_eq!(refused(&newer, Some(&claims)), Some(ErrorCode::Unsupported), "from a newer client");
    let stopping = Decision::Deny { words: None, then: AfterDenial::Stop, keep: None };
    assert_eq!(refused(&stopping, Some(&claims)), Some(ErrorCode::Unsupported), "a part unclaimed");
    let keeping = Decision::Deny { words: None, then: AfterDenial::Continue, keep: Some(rule) };
    assert!(keeping.answers(&request));
    assert_eq!(refused(&keeping, Some(&claims)), Some(ErrorCode::Unsupported), "a rule to keep, unclaimed");
}

#[test]
fn a_decision_that_doesnt_answer_what_was_asked_is_refused() {
    let only_an_option = Question { typed: TypedAnswer::No, ..question("Which?", &["A"], false) };
    let request = approval_request("q", asking(vec![only_an_option])).request;
    let mut claims = Capabilities::default();
    claims.asking.questions = Some(Claimed {});
    let decide = |answers| refusal(&request, &Decision::Answer { answers }, Some(&claims));
    let answering = |picked, typed: Option<&str>| vec![QuestionAnswer { picked, typed: typed.map(str::to_string) }];

    assert!(decide(answering(vec![0], None)).is_none());
    for (refused, why) in [
        (answering(vec![1], None), "an option it doesn't offer"),
        (answering(vec![], Some("Mine")), "typed where only an option can be chosen"),
        (vec![], "no answer for its question"),
    ] {
        assert_eq!(decide(refused).unwrap().code, ErrorCode::InvalidRequest, "{why}");
    }
}
