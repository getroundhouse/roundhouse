use protocol::fixtures::pull_request_wait;
use protocol::model::{Follow, FollowEnd, FollowEnded, ToldBy};
use protocol::worker::{AskReply, DiffComments, FollowAnswer, PullRequestAnswer, StopFollow, WAITS_TOOL, WorkerAsk};
use serde_json::{Value, json};

use super::support::{answered, asks, code, headers, hub_answers};
use super::*;
use crate::tools::mcp::legacy::VERSION as LEGACY;

pub(super) fn said() -> Headers {
    Headers { version: Said::Value(LEGACY.into()), method: Said::Nothing, name: Said::Nothing }
}

pub(super) fn body(method: &str, params: &Value) -> Vec<u8> {
    serde_json::to_vec(&json!({"jsonrpc":"2.0","id":4,"method":method,"params":params})).unwrap()
}

#[tokio::test]
async fn initializes_without_modern_headers_and_offers_its_tools() {
    let (asks, _) = asks();
    let headers = Headers { version: Said::Nothing, method: Said::Nothing, name: Said::Nothing };
    let init = body("initialize", &json!({"protocolVersion":LEGACY,"capabilities":{}}));

    let initialized = answered(&asks, &headers, &init).await.to_json();
    let listed = answered(&asks, &said(), &body("tools/list", &json!({}))).await.to_json();

    assert_eq!(initialized["result"]["protocolVersion"], LEGACY);
    assert_eq!(initialized["result"]["capabilities"], json!({"tools":{}}));
    assert_eq!(initialized["result"]["serverInfo"]["name"], "roundhouse");
    assert!(initialized["result"].get("resultType").is_none());
    let named =
        listed["result"]["tools"].as_array().unwrap().iter().map(|tool| tool["name"].clone()).collect::<Vec<_>>();
    let mut tools = vec![pull_request::NAME, follows::FOLLOW, follows::STOP, diff_comments::NAME];
    tools.extend([proposals::PROPOSE, proposals::REVISE, proposals::WITHDRAW, proposals::GET, project::NAME]);
    tools.extend(["list_workspaces", "get_workspace", "get_workspace_diff", "get_chat", "get_transcript"]);
    tools.push(workspaces::START);
    assert_eq!(named, tools);
    assert!(listed["result"].get("resultType").is_none());
}

#[tokio::test]
async fn an_initialize_header_must_agree_with_its_body() {
    let (asks, _) = asks();
    let init = body("initialize", &json!({"protocolVersion":LEGACY}));

    let refused = answered(&asks, &headers("initialize", None), &init).await;

    assert_eq!(code(&refused), Code::HeaderMismatch);
}

#[tokio::test]
async fn a_legacy_call_uses_the_same_hub_ask_and_legacy_result() {
    let (asks, mut sent) = asks();
    let call = body("tools/call", &json!({"name":pull_request::NAME,"arguments":{}}));
    let headers = said();
    let calling = answered(&asks, &headers, &call);
    let hub = hub_answers(&asks, &mut sent, Ok(AskReply::PullRequest(PullRequestAnswer { pull_request: None })));

    let (answer, asked) = tokio::join!(calling, hub);

    assert_eq!(asked, WorkerAsk::PullRequest);
    assert_eq!(
        answer.to_json()["result"],
        json!({"content":[{"type":"text",
        "text":r#"{"pull_request":null}"#}],"isError":false,"structuredContent":{"pull_request":null}})
    );
}

#[tokio::test]
async fn a_legacy_client_reads_the_diffs_comments_through_the_same_hub_ask() {
    let (asks, mut sent) = asks();
    let call = body("tools/call", &json!({"name":diff_comments::NAME,"arguments":{}}));
    let headers = said();
    let calling = answered(&asks, &headers, &call);
    let hub = hub_answers(&asks, &mut sent, Ok(AskReply::DiffComments(DiffComments { comments: vec![] })));

    let (answer, asked) = tokio::join!(calling, hub);

    assert_eq!(asked, WorkerAsk::DiffComments);
    assert_eq!(
        answer.to_json()["result"],
        json!({"content":[{"type":"text","text":r#"{"comments":[]}"#}],"isError":false,"structuredContent":{"comments":[]}})
    );
}

/// As Codex's CLI follows, with no task and no call named: the same ask as the current protocol's, answered at once.
#[tokio::test]
async fn a_legacy_client_follows_and_stops_through_the_same_hub_asks() {
    let (asks, mut sent) = asks();
    let follow = body(
        "tools/call",
        &json!({"name":follows::FOLLOW,"arguments":{"pull_requests":[7],"until":"required_checks"}}),
    );
    let stop = body("tools/call", &json!({"name":follows::STOP,"arguments":{"follow":"roundhouse://follow/f1"}}));
    let following = Follow { told_by: ToldBy::Queue, ..pull_request_wait("f1") };
    let ended = Some(FollowEnded { at_ms: 2, how: FollowEnd::Cancelled });
    let stopped = Follow { ended, ..following.clone() };
    let (headers, reply) =
        (said(), |follow| Ok(AskReply::Follow(FollowAnswer { follow, already: Vec::new(), earlier: None })));

    let (followed, started) =
        tokio::join!(answered(&asks, &headers, &follow), hub_answers(&asks, &mut sent, reply(following)));
    let (unfollowed, stopping) =
        tokio::join!(answered(&asks, &headers, &stop), hub_answers(&asks, &mut sent, reply(stopped)));

    let WorkerAsk::StartFollow(started) = started else { panic!("asked {started:?}") };
    assert_eq!(started.call, None, "Codex's CLI names no call");
    assert_eq!(stopping, WorkerAsk::StopFollow(StopFollow { follow: "f1".into() }));
    let (followed, unfollowed) = (followed.to_json(), unfollowed.to_json());
    assert!(followed["result"].get("resultType").is_none());
    for (answer, ended) in [(followed, false), (unfollowed, true)] {
        let body = &answer["result"]["structuredContent"];
        assert_eq!(body["follow"], "roundhouse://follow/f1");
        assert_eq!(body["ended"], ended);
        assert_eq!(answer["result"]["content"][0]["text"], body.to_string());
    }
}

#[tokio::test]
async fn a_legacy_client_cannot_wait_or_manipulate_tasks() {
    let (asks, mut sent) = asks();
    for (method, params, expected) in [
        (
            "tools/call",
            json!({"name":WAITS_TOOL,"arguments":{"pull_requests":[7],"until":"merged"}}),
            Code::InvalidParams,
        ),
        ("tasks/get", json!({"taskId":"w"}), Code::MethodNotFound),
        ("tasks/cancel", json!({"taskId":"w"}), Code::MethodNotFound),
    ] {
        let result = answered(&asks, &said(), &body(method, &params)).await;

        assert_eq!(code(&result), expected);
        assert!(sent.try_recv().is_err(), "refused before the hub is asked");
    }
}
