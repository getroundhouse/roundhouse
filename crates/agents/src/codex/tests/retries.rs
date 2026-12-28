use protocol::event::{EventBody, FailureKind, RequestFailure, TurnOutcome};
use protocol::model::RunId;
use protocol::tail::{Retrying, Tail};
use serde_json::{Value, json};

use super::script::{bodies, message, play, turn};
use crate::AgentOutput;
use crate::codex::claims::claims;

fn error(retry: bool, problem: &Value) -> Value {
    json!({"method":"error","params":{"threadId":"thread","turnId":"root-turn","willRetry":retry,"error":problem}})
}

fn reconnecting(message: &str) -> Value {
    error(true, &json!({"message":message,"codexErrorInfo":{"responseStreamDisconnected":{"httpStatusCode":503}}}))
}

fn failed(problem: &Value) -> Value {
    let mut end = turn("thread", "root-turn", "failed");
    end["params"]["turn"]["error"] = problem.clone();
    end
}

#[tokio::test]
async fn reconnecting_lasts_only_until_codex_writes_again_and_leaves_no_error() {
    let output = play(vec![
        turn("thread", "root-turn", "inProgress"),
        json!({"method":"item/reasoning/summaryTextDelta","params":{"threadId":"thread","turnId":"root-turn",
            "itemId":"thought","delta":"Looking at"}}),
        reconnecting("Reconnecting... 1/3"),
        reconnecting("Reconnecting... 2/3"),
        message("thread", "root-turn", "Back online"),
        reconnecting("Connection interrupted"),
        reconnecting("Reconnecting... 0/0"),
        turn("thread", "root-turn", "completed"),
    ])
    .await;

    let mut tail = Tail::default();
    let run = RunId::new(1);
    let mut tries = Vec::new();
    for out in &output {
        if let AgentOutput::Delta(delta) = out {
            tail.apply(delta);
        }
        if let AgentOutput::Retrying(retry) = out {
            assert!(tail.messages.is_empty(), "{tail:?}");
            tail.retrying(run, *retry);
            tries.push(*retry);
        }
        if let AgentOutput::Event { body, .. } = out {
            tail.on_agent_event(run, body);
            if matches!(body, EventBody::Assistant { .. } | EventBody::TurnEnded { .. }) {
                assert_eq!(tail.retrying, None);
            }
        }
    }
    let retry = |attempt, of| Retrying { run: None, attempt, of, status: Some(503), delay_ms: None };
    assert_eq!(tries, [retry(1, Some(3)), retry(2, Some(3)), retry(1, None), retry(2, None)]);
    assert!(claims().output.retries.is_some());
    assert!(matches!(outcomes(&output).as_slice(),
        [EventBody::TurnEnded { outcome: TurnOutcome::Success, errors, request_failed: false, .. }] if errors.is_empty()
    ));
}

fn outcomes(output: &[AgentOutput]) -> Vec<&EventBody> {
    bodies(output)
        .into_iter()
        .filter(|event| {
            matches!(event, EventBody::RequestFailed { .. } | EventBody::TurnEnded { .. } | EventBody::Notice { .. })
        })
        .collect()
}

fn only_failure(output: &[AgentOutput]) -> &RequestFailure {
    let events = outcomes(output);
    let [
        EventBody::RequestFailed { subagent: None, failure, again: None, .. },
        EventBody::TurnEnded { outcome: TurnOutcome::Error, errors, request_failed: true, .. },
    ] = events.as_slice()
    else {
        panic!("{events:?}");
    };
    assert!(errors.is_empty());
    failure
}

#[tokio::test]
async fn a_failed_request_is_explained_once_even_when_codex_says_it_twice() {
    let problem = |info: Value| json!({"message":"Please try later.","codexErrorInfo":info});
    let server = problem(json!("internalServerError"));
    let limit = problem(json!("usageLimitExceeded"));
    let stream = problem(json!({"httpConnectionFailed":{"httpStatusCode":503}}));
    let throttled = problem(json!({"responseTooManyFailedAttempts":{"httpStatusCode":429}}));
    let refusal = json!({"codexErrorInfo":"other",
        "message":json!({"error":{"type":"invalid_request_error","message":"Please try later."}}).to_string()});
    let untyped = json!({"codexErrorInfo":"other",
        "message":json!({"status":400,"error":{"type":null,"message":"Please try later."}}).to_string()});
    for ((notification, end, kind), http_status) in [
        (Some(&server), failed(&server), FailureKind::ServerError),
        (None, failed(&stream), FailureKind::Overloaded),
        (Some(&limit), failed(&Value::Null), FailureKind::Limit),
        (Some(&throttled), failed(&throttled), FailureKind::Limit),
        (Some(&refusal), failed(&refusal), FailureKind::Refused),
        (Some(&untyped), failed(&Value::Null), FailureKind::Refused),
    ]
    .into_iter()
    .zip([None, Some(503), None, Some(429), None, Some(400)])
    {
        let mut actions = vec![turn("thread", "root-turn", "inProgress")];
        if kind == FailureKind::ServerError {
            actions.push(reconnecting("Reconnecting... 1/1"));
        }
        if let Some(notified) = notification {
            actions.push(error(false, notified));
        }
        actions.push(end);
        let output = play(actions).await;
        let failure = only_failure(&output);
        assert_eq!(
            *failure,
            RequestFailure { http_status, message: "Please try later.".into(), kind, resets_at_ms: None }
        );
    }
}

#[tokio::test]
async fn only_a_refusal_of_an_unsupported_input_item_suggests_fresh_context() {
    let code = "subscription_sharing_unsupported_capability";
    let words = "This item isn't supported.";
    let refusal = |code: &str, param: &str| json!({"error":{"type":"invalid_request_error","code":code,"param":param,"message":words}});
    let problem = |info: &str, body: &Value| json!({"codexErrorInfo":info,"message":body.to_string()});
    let input = refusal(code, "input");
    let missing_param = json!({"status":400,"error":{"code":code,"message":words}});
    let mut wrong_status = input.clone();
    wrong_status["status"] = json!(503);
    for (problem, kind) in [
        (problem("other", &input), FailureKind::UnsupportedInput),
        (problem("badRequest", &input), FailureKind::UnsupportedInput),
        (problem("other", &refusal(code, "tools")), FailureKind::Refused),
        (problem("other", &refusal("invalid_value", "input")), FailureKind::Refused),
        (problem("other", &missing_param), FailureKind::Refused),
        (problem("other", &wrong_status), FailureKind::Refused),
        (json!({"codexErrorInfo":"badRequest","message":words}), FailureKind::Refused),
        (json!({"codexErrorInfo":"usageLimitExceeded","message":words}), FailureKind::Limit),
    ] {
        let output =
            play(vec![turn("thread", "root-turn", "inProgress"), error(false, &problem), failed(&problem)]).await;
        let failure = only_failure(&output);
        assert_eq!(failure.kind, kind, "{problem}");
        assert_eq!(failure.message, words);
    }
}

#[tokio::test]
async fn an_unsupported_input_item_needs_no_provider_wording_or_repeat_in_the_turn() {
    let body = json!({"status":400,"error":{"code":"subscription_sharing_unsupported_capability","param":"input"}});
    let problem = json!({"codexErrorInfo":"other","message":body.to_string()});
    let output =
        play(vec![turn("thread", "root-turn", "inProgress"), error(false, &problem), failed(&Value::Null)]).await;
    let failure = only_failure(&output);
    assert_eq!(failure.kind, FailureKind::UnsupportedInput);
    assert_eq!(failure.message, "The service rejected an unsupported input item.");
}

#[tokio::test]
async fn a_bad_request_without_a_reason_explains_how_to_restart_and_try_again() {
    for message in [Some("Bad Request"), None] {
        let body = json!({"error":{"message":message,"type":null,"code":null,"param":null},"status":400});
        let problem = json!({"codexErrorInfo":"other","message":serde_json::to_string_pretty(&body).unwrap()});
        let output =
            play(vec![turn("thread", "root-turn", "inProgress"), error(false, &problem), failed(&problem)]).await;

        let failure = only_failure(&output);
        assert_eq!(failure.kind, FailureKind::Refused);
        assert!(failure.message.contains("HTTP 400"));
        assert!(failure.message.contains("Restart agent"));
        assert!(!failure.message.contains('{'));
    }
}

#[tokio::test]
async fn a_failed_credential_command_explains_how_to_recover_once_without_showing_the_command() {
    for (reason, kind, advice) in [
        ("account", FailureKind::SignIn, "Connect again"),
        ("renewal", FailureKind::Unknown, "Try again"),
        ("unreachable", FailureKind::Unknown, "Try again"),
    ] {
        let report = json!({"roundhouse_codex_login":reason});
        let problem = json!({"codexErrorInfo":"other","message":format!(
            "provider auth command `/private/roundhoused` exited with status exit status: 1: {report}"
        )});
        let output =
            play(vec![turn("thread", "root-turn", "inProgress"), error(false, &problem), failed(&problem)]).await;

        let failure = only_failure(&output);
        assert_eq!(failure.kind, kind);
        assert!(failure.message.contains(advice));
        assert!(!failure.message.contains("/private"));
        assert!(!failure.message.contains("roundhouse_codex_login"));
    }
}

#[tokio::test]
async fn a_sandbox_failure_has_one_explanation_and_a_late_retry_cannot_belong_to_the_next_turn() {
    let problem = json!({"message":"Can't start sandbox","codexErrorInfo":"sandboxError"});
    let output = play(vec![
        turn("thread", "root-turn", "inProgress"),
        error(false, &problem),
        failed(&problem),
        turn("thread", "next", "inProgress"),
        reconnecting("Reconnecting... 1/2"),
        turn("thread", "next", "interrupted"),
    ])
    .await;
    assert!(!output.iter().any(|out| matches!(out, AgentOutput::Retrying(_))));
    let events = outcomes(&output);
    assert!(
        matches!(events.as_slice(), [
        EventBody::TurnEnded { outcome: TurnOutcome::Error, errors, request_failed: false, .. },
        EventBody::TurnEnded { outcome: TurnOutcome::Cancelled, request_failed: false, .. },
    ] if errors == &["Can't start sandbox"]),
        "{events:?}"
    );
}
