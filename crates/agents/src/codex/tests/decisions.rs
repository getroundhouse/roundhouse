use protocol::capability::approvals::{Asks, Request};
use protocol::capability::asking::{ServerRequest, ServerWants, TypedAnswer};
use protocol::fixtures::{approval_request, asking, passed_decisions, plan, question, to_run};
use serde_json::json;

use crate::codex::approvals::can_answer;
use crate::codex::claims::claims;
use crate::codex::state::NativeRequest;

#[test]
fn every_decision_the_hub_passes_on_reaches_codex() {
    let request = |asks| approval_request("asked", asks).request;
    let chosen = protocol::capability::asking::Question { typed: TypedAnswer::No, ..question("Which?", &["A"], false) };
    let asked: [(NativeRequest, Request); 5] = [
        (NativeRequest::Command { id: json!(1), call: "list".into() }, request(to_run("ls"))),
        (NativeRequest::File(json!(2)), request(to_run("ls"))),
        (
            NativeRequest::Questions { id: json!(3), keys: vec!["which".into(), "why".into()] },
            request(asking(vec![chosen, question("Why?", &[], false)])),
        ),
        (
            NativeRequest::Server(json!(4)),
            request(Asks::Server(ServerRequest {
                server: "example".into(),
                message: "Continue?".into(),
                wants: ServerWants::Form { fields: Vec::new() },
            })),
        ),
        (NativeRequest::Plan, request(plan("1. Read"))),
    ];

    for (native, request) in asked {
        let passed = passed_decisions(&request, &claims());
        assert!(!passed.is_empty(), "{:?} takes something", request.asks);
        for decision in passed {
            assert!(can_answer(&native, &request, &decision), "{decision:?} on {:?}", request.asks);
        }
    }
}
