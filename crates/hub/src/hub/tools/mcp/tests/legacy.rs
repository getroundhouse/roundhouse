use protocol::worker::WAITS_TOOL;
use serde_json::json;

use super::*;

#[tokio::test]
async fn initializes_without_modern_headers_and_offers_its_tools() {
    let server = Server::new();
    let headers = Headers { version: Said::Nothing, method: Said::Nothing, name: Said::Nothing };
    let init = body("initialize", &json!({"protocolVersion":LEGACY,"capabilities":{}}));

    let initialized = answered(&server, &headers, &init).await.to_json();
    let listed = answered(&server, &said(), &body("tools/list", &json!({}))).await.to_json();

    assert_eq!(initialized["result"]["protocolVersion"], LEGACY);
    assert_eq!(initialized["result"]["capabilities"], json!({"tools":{}, "resources":{}}));
    assert_eq!(initialized["result"]["serverInfo"]["name"], "roundhouse");
    assert!(initialized["result"].get("resultType").is_none());
    let named =
        listed["result"]["tools"].as_array().unwrap().iter().map(|tool| tool["name"].clone()).collect::<Vec<_>>();
    let mut tools = vec![pull_request::NAME, follows::CHAT, follows::FOLLOW, follows::STOP, diff_comments::NAME];
    tools.extend([
        proposals::PROPOSE,
        proposals::REVISE,
        proposals::WITHDRAW,
        proposals::GET,
        proposals::ANSWER,
        questions::ANSWER,
        project::NAME,
        project::UPDATE,
        "list_projects",
    ]);
    tools.extend([
        "list_workspace_sections",
        "list_workspaces",
        "get_workspace",
        "get_workspace_diff",
        "get_chat",
        "get_transcript",
        "get_diagnostics",
        "get_telemetry_schema",
        "query_telemetry",
        "search_transcript",
        "get_model_catalog",
        "get_model_scale",
    ]);
    tools.extend([workspaces::START, workspaces::chat::NAME, "prompt_chat", "change_chat_queue"]);
    tools.extend(super::discovery::CONTROLS);
    tools.extend([computers::LIST, computers::RUN, computers::WATCH, computers::STOP]);
    assert_eq!(named, tools);
    assert!(listed["result"].get("resultType").is_none());
}

#[tokio::test]
async fn an_initialize_header_must_agree_with_its_body() {
    let server = Server::new();
    let init = body("initialize", &json!({"protocolVersion":LEGACY}));

    let refused = answered(&server, &headers("initialize", None), &init).await;

    assert_eq!(code(&refused), Code::HeaderMismatch);
}

#[tokio::test]
async fn a_legacy_client_reads_the_diffs_comments_without_a_result_type() {
    let server = Server::new();
    let call = body("tools/call", &json!({"name":diff_comments::NAME,"arguments":{}}));
    let answer = answered(&server, &said(), &call).await;
    assert_eq!(
        answer.to_json()["result"],
        json!({"content":[{"type":"text","text":r#"{"comments":[]}"#}],"isError":false,"structuredContent":{"comments":[]}})
    );
}

#[tokio::test]
async fn a_legacy_client_cannot_wait_or_manipulate_tasks() {
    let server = Server::new();
    for (method, params, expected) in [
        (
            "tools/call",
            json!({"name":WAITS_TOOL,"arguments":{"pull_requests":[7],"until":"merged"}}),
            Code::InvalidParams,
        ),
        ("tasks/get", json!({"taskId":"w"}), Code::MethodNotFound),
        ("tasks/cancel", json!({"taskId":"w"}), Code::MethodNotFound),
    ] {
        let result = answered(&server, &said(), &body(method, &params)).await;

        assert_eq!(code(&result), expected);
    }
}

#[tokio::test]
async fn retrying_a_legacy_call_after_its_follow_changed_and_stopped_returns_the_ended_follow() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, _github) = crate::hub::tests::hub_on_github(dir.path()).await;
    pull_requests.set(7, github::PullRequestState::Open);
    let server = Server { hub, link: crate::worker_link::WorkerLink::unconnected(), dir };
    let follow = |until: &str| {
        body("tools/call", &json!({"name":follows::FOLLOW,"arguments":{"pull_requests":[7],"until":until}}))
    };

    let original = follow("required_checks");
    let first = server.forward("start", said(), &original).await;
    let id = &first["result"]["structuredContent"]["follow_id"];
    assert!(!id.as_str().unwrap().is_empty(), "{first}");
    // Changing the follow replaces its key. Only the original call's receipt can find it after it ends.
    let changed = server.forward("change", said(), &follow("merged")).await;
    assert_eq!(changed["result"]["structuredContent"]["change"], "updated", "{changed}");
    let stop = body("tools/call", &json!({"name":follows::STOP,"arguments":{"follow_id":id}}));
    let stopped = server.forward("stop", said(), &stop).await;
    let again = server.forward("start", said(), &original).await;
    assert_eq!(again["result"]["structuredContent"]["until"], "merged", "{again}");
    assert!(server.hub.session_get("s".into()).await.unwrap().follows.is_empty());
    for (answer, ended) in [(&first, false), (&changed, false), (&stopped, true), (&again, true)] {
        assert!(answer["result"].get("resultType").is_none());
        let record = &answer["result"]["structuredContent"];
        assert_eq!(record["follow_id"], *id);
        assert_eq!(record["follow_ended"], ended);
        assert_eq!(answer["result"]["content"][0]["text"], record.to_string());
    }
}
