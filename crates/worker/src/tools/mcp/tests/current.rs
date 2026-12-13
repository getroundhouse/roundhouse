use protocol::client::{ApiError, ErrorCode};
use protocol::fixtures::pull_request_wait;
use protocol::model::{DiffComment, DiffSide, Follow, FollowEnd, FollowEnded, Rev, ToldBy};
use protocol::worker::{
    AskAnswer, AskOutcome, AskReply, CancelWait, DiffComments, FollowAnswer, PullRequestAnswer, PullRequestWaitUntil,
    ReadWait, StopFollow, WAITS_TOOL, WaitAnswer, WorkerAsk, WorkerFrame,
};
use serde_json::{Value, json};

use super::support::{answered, asks, caller, code, headers, hub_answers, offering_tasks, request};
use super::*;
use crate::tools::wait::tests::{ended, waiting};
use crate::tools::{Tools, pull_requests};

#[tokio::test]
async fn discovering_says_which_version_it_speaks_and_that_it_has_tools() {
    let (asks, _) = asks();

    let answer = answered(&asks, &headers("server/discover", None), &request("server/discover", &json!({}))).await;

    let json = answer.to_json();
    assert_eq!(json["id"], 7);
    assert_eq!(json["result"]["supportedVersions"], json!([VERSION]));
    assert_eq!(json["result"]["capabilities"]["tools"], json!({}));
    assert_eq!(json["result"]["capabilities"]["extensions"], json!({ TASKS: {} }), "it says it can answer with a task");
    assert_eq!(json["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["name"], "roundhouse");
}

/// Alike whether the client takes tasks, since none of them starts one.
#[tokio::test]
async fn the_tools_listed_are_the_ones_it_answers() {
    let (asks, _) = asks();

    let answer = answered(&asks, &headers("tools/list", None), &offering_tasks("tools/list", &json!({}))).await;
    let without_tasks = answered(&asks, &headers("tools/list", None), &request("tools/list", &json!({}))).await;
    let discover_with =
        answered(&asks, &headers("server/discover", None), &offering_tasks("server/discover", &json!({}))).await;
    let discover_without =
        answered(&asks, &headers("server/discover", None), &request("server/discover", &json!({}))).await;

    let names = |answer: &Answer| {
        let tools = answer.to_json()["result"]["tools"].clone();
        let tools = tools.as_array().cloned().unwrap_or_default();
        tools.iter().map(|tool| tool["name"].as_str().unwrap_or_default().to_string()).collect::<Vec<_>>()
    };
    let all = [
        pull_requests::READ,
        follows::FOLLOW,
        follows::STOP,
        diff_comments::NAME,
        proposals::PROPOSE,
        proposals::REVISE,
        proposals::WITHDRAW,
        proposals::GET,
        project::NAME,
        workspaces::START,
    ];
    assert_eq!(names(&answer), all);
    assert_eq!(answer.to_json()["result"]["tools"], without_tasks.to_json()["result"]["tools"]);
    for name in all {
        assert!(Tool::named(name).is_some(), "{name} is answered");
    }
    let tools = answer.to_json()["result"]["tools"].clone();
    for tool in tools.as_array().unwrap() {
        let changes = [
            follows::FOLLOW,
            follows::STOP,
            proposals::PROPOSE,
            proposals::REVISE,
            proposals::WITHDRAW,
            workspaces::START,
        ];
        let reads = !changes.into_iter().any(|name| tool["name"] == *name);
        assert_eq!(
            tool["annotations"]["readOnlyHint"], reads,
            "only following, proposing and starting a workspace change what the hub keeps: {}",
            tool["name"]
        );
    }
    let instructions = |answer: &Answer| answer.to_json()["result"]["instructions"].clone();
    assert_eq!(instructions(&discover_with), instructions(&discover_without));
    assert!(instructions(&discover_with).as_str().unwrap_or_default().contains("following them"));
}

#[tokio::test]
async fn a_version_it_doesnt_speak_is_refused_naming_the_one_it_does() {
    let (asks, _) = asks();
    let mut body: Value = serde_json::from_slice(&request("tools/list", &json!({}))).unwrap();
    body["params"]["_meta"][VERSION_KEY] = json!("2025-11-25");
    let mut said = headers("tools/list", None);
    said.version = Said::Value("2025-11-25".into());

    let answer = answered(&asks, &said, &serde_json::to_vec(&body).unwrap()).await;

    assert_eq!(code(&answer), Code::UnsupportedVersion);
    let data = &answer.to_json()["error"]["data"];
    assert_eq!(data["supported"], json!([VERSION, crate::tools::mcp::legacy::VERSION]));
    assert_eq!(data["requested"], "2025-11-25");
}

#[tokio::test]
async fn the_handshake_of_the_versions_before_is_refused_naming_the_one_it_speaks() {
    let (asks, _) = asks();
    let body =
        json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": { "protocolVersion": "2025-11-25" } });
    let said = Headers { version: Said::Nothing, method: Said::Nothing, name: Said::Nothing };

    let answer = answered(&asks, &said, &serde_json::to_vec(&body).unwrap()).await;

    assert_eq!(code(&answer), Code::UnsupportedVersion);
    assert_eq!(answer.to_json()["error"]["data"]["requested"], "2025-11-25");
}

#[tokio::test]
async fn headers_that_dont_say_what_the_body_does_are_refused() {
    let (asks, _) = asks();
    let call = request("tools/call", &json!({ "name": pull_request::NAME }));
    let cases = [
        ("no version", Headers { version: Said::Nothing, ..headers("tools/call", Some(pull_request::NAME)) }),
        ("no method", Headers { method: Said::Nothing, ..headers("tools/call", Some(pull_request::NAME)) }),
        ("another method", headers("tools/list", Some(pull_request::NAME))),
        ("no name", headers("tools/call", None)),
        ("another name", headers("tools/call", Some("something_else"))),
        ("an unreadable name", Headers { name: Said::Unreadable, ..headers("tools/call", None) }),
    ];

    for (case, said) in cases {
        assert_eq!(code(&answered(&asks, &said, &call).await), Code::HeaderMismatch, "{case}");
    }
}

#[tokio::test]
async fn a_method_or_tool_it_doesnt_have_is_refused() {
    let (asks, _) = asks();

    let method = answered(&asks, &headers("prompts/list", None), &request("prompts/list", &json!({}))).await;
    let tool = answered(
        &asks,
        &headers("tools/call", Some("make_coffee")),
        &request("tools/call", &json!({ "name": "make_coffee" })),
    )
    .await;

    assert_eq!(code(&method), Code::MethodNotFound);
    assert_eq!(code(&tool), Code::InvalidParams);
}

#[tokio::test]
async fn a_notification_is_taken_and_what_isnt_json_rpc_is_refused() {
    let (asks, _) = asks();
    let said = headers("tools/list", None);
    let notification = br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;

    let taken = answer(Served::Roundhouse, &Tools::for_a_test(asks.clone()), &caller(), &said, notification).await;
    let garbled = answered(&asks, &said, b"{not json").await;
    let refused = [
        (&br#"{"jsonrpc":"2.0","id":3}"#[..], json!(3), "no method"),
        (br#"{"id":3,"method":"tools/list"}"#, json!(3), "not JSON-RPC 2.0"),
        (br#"{"jsonrpc":"2.0","id":null,"method":"tools/list"}"#, Value::Null, "an ID that's null"),
        (br#"{"jsonrpc":"2.0","id":3,"method":5}"#, json!(3), "a method that isn't text"),
        (br#"[{"jsonrpc":"2.0","id":3,"method":"tools/list"}]"#, Value::Null, "a batch"),
    ];

    assert!(matches!(taken, Reply::Accepted));
    assert_eq!(code(&garbled), Code::Parse);
    assert_eq!(garbled.to_json()["id"], Value::Null);
    for (body, id, case) in refused {
        let answer = answered(&asks, &said, body).await;
        assert_eq!(code(&answer), Code::InvalidRequest, "{case}");
        assert_eq!(answer.to_json()["id"], id, "{case}");
    }
}

#[tokio::test]
async fn every_result_says_its_complete_and_lists_say_how_long_to_keep_them() {
    let (asks, _) = asks();

    for method in ["server/discover", "ping", "tools/list"] {
        let result = answered(&asks, &headers(method, None), &request(method, &json!({}))).await.to_json();

        assert_eq!(result["result"]["resultType"], "complete", "{method}");
        if method != "ping" {
            assert_eq!((&result["result"]["ttlMs"], &result["result"]["cacheScope"]), (&json!(0), &json!("public")));
        }
    }
}

#[tokio::test]
async fn a_call_asks_the_hub_for_the_chat_that_called_and_answers_with_what_it_says() {
    let (asks, mut sent) = asks();
    let call = request("tools/call", &json!({ "name": pull_request::NAME, "arguments": {} }));
    let said = headers("tools/call", Some(pull_request::NAME));
    let calling = answered(&asks, &said, &call);
    let hub = async {
        let asked = tokio::time::timeout(std::time::Duration::from_secs(5), sent.recv()).await;
        let Ok(Some(WorkerFrame::Ask { id, session_id, ask, .. })) = asked.map(|ask| ask.map(|queued| queued.frame))
        else {
            panic!("the hub wasn't asked")
        };
        assert_eq!((session_id.as_str(), ask), ("s", WorkerAsk::PullRequest));
        let outcome = AskOutcome::Response(AskReply::PullRequest(PullRequestAnswer { pull_request: None }));
        asks.answer(AskAnswer { answer: id, outcome });
    };

    let (answer, ()) = tokio::join!(calling, hub);

    let result = &answer.to_json()["result"];
    assert_eq!(result["isError"], false);
    assert_eq!(result["content"][0]["text"], "This workspace's branch has no pull request on GitHub.");
}

/// A client that takes no tasks, as Antigravity's doesn't, reads them too.
#[tokio::test]
async fn reading_the_diffs_comments_asks_the_hub_for_them_and_says_each() {
    let (asks, mut sent) = asks();
    let call = request("tools/call", &json!({ "name": diff_comments::NAME, "arguments": {} }));
    let said = headers("tools/call", Some(diff_comments::NAME));
    let calling = answered(&asks, &said, &call);
    let comment = DiffComment {
        id: "c".into(),
        workspace_id: "w".into(),
        path: "a.rs".into(),
        side: DiffSide::New,
        line: 2,
        text: "Why this word?".into(),
        created_at_ms: 0,
        rev: Rev::default(),
    };
    let reply = Ok(AskReply::DiffComments(DiffComments { comments: vec![comment] }));
    let hub = hub_answers(&asks, &mut sent, reply);

    let (answer, asked) = tokio::join!(calling, hub);

    assert_eq!(asked, WorkerAsk::DiffComments);
    let result = &answer.to_json()["result"];
    assert_eq!(result["isError"], false);
    let text = result["content"][0]["text"].as_str().unwrap_or_default();
    assert!(text.ends_with("\n- `a.rs:2`: Why this word?"), "{text}");
}

#[tokio::test]
async fn a_call_the_hub_cant_answer_is_the_tools_failure_not_mcps() {
    let (asks, sent) = asks();
    drop(sent);
    let call = request("tools/call", &json!({ "name": pull_request::NAME }));

    let answer = answered(&asks, &headers("tools/call", Some(pull_request::NAME)), &call).await;

    let result = &answer.to_json()["result"];
    assert_eq!(result["isError"], true);
    assert_eq!(result["content"][0]["type"], "text", "{result}");
}

/// As Antigravity's CLI calls, taking no tasks, and with no task to answer: the follow is told through the chat's
/// queue.
#[tokio::test]
async fn following_asks_the_hub_to_start_a_follow_and_answers_at_once_with_its_link() {
    let (asks, mut sent) = asks();
    let arguments = json!({ "pull_requests": [7], "until": "required_checks", "timeout_seconds": 600 });
    let call = request("tools/call", &json!({ "name": follows::FOLLOW, "arguments": arguments }));
    let said = headers("tools/call", Some(follows::FOLLOW));
    let calling = answered(&asks, &said, &call);
    let following = Follow { told_by: ToldBy::Queue, ..pull_request_wait("f1") };
    let hub = hub_answers(
        &asks,
        &mut sent,
        Ok(AskReply::Follow(FollowAnswer { follow: following, already: Vec::new(), earlier: None })),
    );

    let (answer, asked) = tokio::join!(calling, hub);

    let WorkerAsk::StartFollow(asked) = asked else { panic!("asked {asked:?}") };
    assert_eq!(asked.pull_requests.numbers().iter().map(|n| n.get()).collect::<Vec<_>>(), [7]);
    assert_eq!(
        (asked.until, asked.timeout_seconds, asked.call),
        (PullRequestWaitUntil::RequiredChecks, Some(600), None)
    );
    let result = &answer.to_json()["result"];
    assert_eq!((&result["resultType"], &result["isError"]), (&json!("complete"), &json!(false)));
    let text = result["content"][0]["text"].as_str().unwrap_or_default();
    assert!(text.starts_with("Now following #7 until its required checks pass: roundhouse://follow/f1."), "{text}");
}

#[tokio::test]
async fn stopping_asks_the_hub_to_stop_the_follow_its_link_names() {
    let (asks, mut sent) = asks();
    let call =
        request("tools/call", &json!({ "name": follows::STOP, "arguments": { "follow": "roundhouse://follow/f1" } }));
    let said = headers("tools/call", Some(follows::STOP));
    let calling = answered(&asks, &said, &call);
    let ended = Some(FollowEnded { at_ms: 2, how: FollowEnd::Cancelled });
    let stopped = Follow { told_by: ToldBy::Queue, ended, ..pull_request_wait("f1") };
    let hub = hub_answers(
        &asks,
        &mut sent,
        Ok(AskReply::Follow(FollowAnswer { follow: stopped, already: Vec::new(), earlier: None })),
    );

    let (answer, asked) = tokio::join!(calling, hub);

    assert_eq!(asked, WorkerAsk::StopFollow(StopFollow { follow: "f1".into() }));
    assert_eq!(answer.to_json()["result"]["content"][0]["text"], "Stopped following #7: roundhouse://follow/f1.");
}

/// A worker of this build starts no wait, so a CLI that still has the old tool's name is told there's none.
#[tokio::test]
async fn the_old_wait_is_no_tool_and_the_hub_isnt_asked() {
    let (asks, mut sent) = asks();
    let arguments = json!({ "pull_requests": [7], "until": "merged" });
    let call = offering_tasks("tools/call", &json!({ "name": WAITS_TOOL, "arguments": arguments }));

    let refused = answered(&asks, &headers("tools/call", Some(WAITS_TOOL)), &call).await;

    assert_eq!(code(&refused), Code::InvalidParams);
    assert!(sent.try_recv().is_err(), "refused before the hub is asked");
}

#[tokio::test]
async fn a_client_that_doesnt_take_tasks_is_told_asking_after_one_needs_them() {
    let (asks, _) = asks();
    let get = request("tasks/get", &json!({ "taskId": "w1" }));

    let refused = answered(&asks, &headers("tasks/get", Some("w1")), &get).await;

    assert_eq!(code(&refused), Code::MissingCapability);
    let data = &refused.to_json()["error"]["data"];
    assert_eq!(data["requiredCapabilities"]["extensions"], json!({ TASKS: {} }));
}

#[tokio::test]
async fn asking_after_a_task_or_cancelling_it_asks_the_hub_about_the_wait_both_header_and_body_name() {
    let (asks, mut sent) = asks();
    let (get, cancel) = (
        offering_tasks("tasks/get", &json!({ "taskId": "w1" })),
        offering_tasks("tasks/cancel", &json!({ "taskId": "w1" })),
    );
    let (getting, cancelling) = (headers("tasks/get", Some("w1")), headers("tasks/cancel", Some("w1")));
    let merged = Ok(AskReply::Wait(WaitAnswer { wait: ended(FollowEnd::Merged), pull_request: None }));
    let cancelled = Ok(AskReply::Wait(WaitAnswer { wait: ended(FollowEnd::Cancelled), pull_request: None }));

    let (got, get_asked) = tokio::join!(answered(&asks, &getting, &get), hub_answers(&asks, &mut sent, merged));
    let (ended, cancel_asked) =
        tokio::join!(answered(&asks, &cancelling, &cancel), hub_answers(&asks, &mut sent, cancelled));
    let elsewhere = answered(&asks, &headers("tasks/get", Some("w2")), &get).await;

    assert_eq!(get_asked, WorkerAsk::Wait(ReadWait { wait: "w1".into() }));
    assert_eq!(cancel_asked, WorkerAsk::CancelWait(CancelWait { wait: "w1".into() }));
    let got = &got.to_json()["result"];
    assert_eq!((&got["resultType"], &got["status"]), (&json!("complete"), &json!("completed")));
    assert_eq!(ended.to_json()["result"], json!({ "resultType": "complete" }));
    assert_eq!(code(&elsewhere), Code::HeaderMismatch, "the header names another task");
}

#[tokio::test]
async fn a_task_that_isnt_the_chats_is_unknown_and_a_hub_that_cant_say_is_mcps_failure() {
    let (asks, mut sent) = asks();
    let get = offering_tasks("tasks/get", &json!({ "taskId": "w9" }));
    let said = headers("tasks/get", Some("w9"));
    let not_found = Err(ApiError::new(ErrorCode::NotFound, "this chat has no wait w9"));
    let unavailable = Err(ApiError::new(ErrorCode::Unavailable, "the worker lost its hub"));

    let (unknown, _) = tokio::join!(answered(&asks, &said, &get), hub_answers(&asks, &mut sent, not_found));
    let (failed, _) = tokio::join!(answered(&asks, &said, &get), hub_answers(&asks, &mut sent, unavailable));

    assert_eq!(code(&unknown), Code::InvalidParams);
    assert_eq!(code(&failed), Code::Internal, "the CLI asks again after an error");
}

/// The Claude CLI cancels this way the task of a call interrupted just as it was answered, so the wait doesn't run
/// on.
#[tokio::test]
async fn a_task_cancelled_without_its_name_in_a_header_is_still_cancelled() {
    let (asks, mut sent) = asks();
    let cancel = offering_tasks("tasks/cancel", &json!({ "taskId": "w1" }));
    let unnamed = headers("tasks/cancel", None);
    let cancelled = Ok(AskReply::Wait(WaitAnswer { wait: ended(FollowEnd::Cancelled), pull_request: None }));

    let (answer, asked) = tokio::join!(answered(&asks, &unnamed, &cancel), hub_answers(&asks, &mut sent, cancelled));

    assert_eq!(asked, WorkerAsk::CancelWait(CancelWait { wait: "w1".into() }));
    assert_eq!(answer.to_json()["result"], json!({ "resultType": "complete" }));
}

#[tokio::test]
async fn an_update_to_a_task_is_taken_and_an_offer_of_nothing_is_no_offer() {
    let (asks, mut sent) = asks();
    let update = offering_tasks("tasks/update", &json!({ "taskId": "w1", "inputResponses": {} }));
    let said = headers("tasks/update", Some("w1"));
    let waits = Ok(AskReply::Wait(WaitAnswer { wait: waiting(), pull_request: None }));
    let mut no_offer: Value = serde_json::from_slice(&offering_tasks("tasks/get", &json!({ "taskId": "w1" }))).unwrap();
    no_offer["params"]["_meta"][CAPABILITIES_KEY]["extensions"][TASKS] = Value::Null;

    let (updated, asked) = tokio::join!(answered(&asks, &said, &update), hub_answers(&asks, &mut sent, waits));
    let refused = answered(&asks, &headers("tasks/get", Some("w1")), &serde_json::to_vec(&no_offer).unwrap()).await;

    assert_eq!(asked, WorkerAsk::Wait(ReadWait { wait: "w1".into() }));
    assert_eq!(updated.to_json()["result"], json!({ "resultType": "complete" }));
    assert_eq!(code(&refused), Code::MissingCapability);
}
