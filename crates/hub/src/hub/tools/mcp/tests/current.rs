use protocol::worker::WAITS_TOOL;
use serde_json::{Value, json};

use super::*;

#[tokio::test]
async fn discovering_says_which_version_it_speaks_and_that_it_has_tools() {
    let server = Server::new();

    let answer = answered(&server, &headers("server/discover", None), &request("server/discover", &json!({}))).await;

    let json = answer.to_json();
    assert_eq!(json["id"], 7);
    assert_eq!(json["result"]["supportedVersions"], json!([VERSION]));
    assert_eq!(json["result"]["capabilities"]["tools"], json!({}));
    assert_eq!(json["result"]["capabilities"]["resources"], json!({}));
    assert_eq!(
        json["result"]["capabilities"]["extensions"],
        json!({ TASKS: {}, "io.modelcontextprotocol/skills": {} })
    );
    assert_eq!(json["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["name"], "roundhouse");
}

#[tokio::test]
async fn a_version_it_doesnt_speak_is_refused_naming_the_one_it_does() {
    let server = Server::new();
    let mut body: Value = serde_json::from_slice(&request("tools/list", &json!({}))).unwrap();
    body["params"]["_meta"][VERSION_KEY] = json!("2025-11-25");
    let mut said = headers("tools/list", None);
    said.version = Said::Value("2025-11-25".into());

    let answer = answered(&server, &said, &serde_json::to_vec(&body).unwrap()).await;

    assert_eq!(code(&answer), Code::UnsupportedVersion);
    let data = &answer.to_json()["error"]["data"];
    assert_eq!(data["supported"], json!([VERSION, LEGACY]));
    assert_eq!(data["requested"], "2025-11-25");
}

#[tokio::test]
async fn the_handshake_of_the_versions_before_is_refused_naming_the_one_it_speaks() {
    let server = Server::new();
    let body =
        json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": { "protocolVersion": "2025-11-25" } });
    let said = Headers { version: Said::Nothing, method: Said::Nothing, name: Said::Nothing };

    let answer = answered(&server, &said, &serde_json::to_vec(&body).unwrap()).await;

    assert_eq!(code(&answer), Code::UnsupportedVersion);
    assert_eq!(answer.to_json()["error"]["data"]["requested"], "2025-11-25");
}

#[tokio::test]
async fn headers_that_dont_say_what_the_body_does_are_refused() {
    let server = Server::new();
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
        assert_eq!(code(&answered(&server, &said, &call).await), Code::HeaderMismatch, "{case}");
    }
}

#[tokio::test]
async fn a_method_or_tool_it_doesnt_have_is_refused() {
    let server = Server::new();

    let method = answered(&server, &headers("prompts/list", None), &request("prompts/list", &json!({}))).await;
    let tool = answered(
        &server,
        &headers("tools/call", Some("make_coffee")),
        &request("tools/call", &json!({ "name": "make_coffee" })),
    )
    .await;

    assert_eq!(code(&method), Code::MethodNotFound);
    assert_eq!(code(&tool), Code::InvalidParams);
}

#[tokio::test]
async fn a_notification_is_taken_and_what_isnt_json_rpc_is_refused() {
    let server = Server::new();
    let said = headers("tools/list", None);
    let notification = br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;

    let taken = server.serve(&said, notification).await;
    let garbled = answered(&server, &said, b"{not json").await;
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
        let answer = answered(&server, &said, body).await;
        assert_eq!(code(&answer), Code::InvalidRequest, "{case}");
        assert_eq!(answer.to_json()["id"], id, "{case}");
    }
}

#[tokio::test]
async fn every_result_says_its_complete_and_lists_say_how_long_to_keep_them() {
    let server = Server::new();

    for method in ["server/discover", "ping", "tools/list"] {
        let result = answered(&server, &headers(method, None), &request(method, &json!({}))).await.to_json();

        assert_eq!(result["result"]["resultType"], "complete", "{method}");
        if method != "ping" {
            assert_eq!((&result["result"]["ttlMs"], &result["result"]["cacheScope"]), (&json!(0), &json!("public")));
        }
    }
}

#[tokio::test]
async fn the_old_wait_is_no_tool() {
    let server = Server::new();
    let arguments = json!({ "pull_requests": [7], "until": "merged" });
    let call = offering_tasks("tools/call", &json!({ "name": WAITS_TOOL, "arguments": arguments }));

    let refused = answered(&server, &headers("tools/call", Some(WAITS_TOOL)), &call).await;

    assert_eq!(code(&refused), Code::InvalidParams);
}

#[tokio::test]
async fn a_client_that_doesnt_take_tasks_is_told_asking_after_one_needs_them() {
    let server = Server::new();
    let get = request("tasks/get", &json!({ "taskId": "w1" }));

    let refused = answered(&server, &headers("tasks/get", Some("w1")), &get).await;

    assert_eq!(code(&refused), Code::MissingCapability);
    let data = &refused.to_json()["error"]["data"];
    assert_eq!(data["requiredCapabilities"]["extensions"], json!({ TASKS: {} }));
}

#[tokio::test]
async fn a_resumed_agent_can_read_update_and_cancel_a_task_started_by_an_older_worker() {
    let server = Server::new();
    server.hub.store.start_follow(&protocol::fixtures::pull_request_wait("w1")).unwrap();
    let get = offering_tasks("tasks/get", &json!({"taskId":"w1"}));
    let update = offering_tasks("tasks/update", &json!({"taskId":"w1","inputResponses":{}}));
    let cancel = offering_tasks("tasks/cancel", &json!({"taskId":"w1"}));
    let head = headers("tasks/get", Some("w1"));
    let mut no_offer: Value = serde_json::from_slice(&get).unwrap();
    no_offer["params"]["_meta"][CAPABILITIES_KEY]["extensions"][TASKS] = Value::Null;

    let got = answered(&server, &head, &get).await;
    let updated = answered(&server, &headers("tasks/update", Some("w1")), &update).await;
    let elsewhere = answered(&server, &headers("tasks/get", Some("w2")), &get).await;
    let refused = answered(&server, &head, &serde_json::to_vec(&no_offer).unwrap()).await;
    // Claude sometimes omits Mcp-Name when it cancels.
    let cancelled = answered(&server, &headers("tasks/cancel", None), &cancel).await;
    let ended = answered(&server, &head, &get).await;

    assert_eq!(got.to_json()["result"]["status"], "working");
    assert_eq!(updated.to_json()["result"], json!({"resultType":"complete"}));
    assert_eq!(code(&elsewhere), Code::HeaderMismatch);
    assert_eq!(code(&refused), Code::MissingCapability);
    assert_eq!(cancelled.to_json()["result"], json!({"resultType":"complete"}));
    assert_eq!(ended.to_json()["result"]["status"], "cancelled");
}

#[tokio::test]
async fn a_task_that_isnt_the_chats_is_unknown() {
    let server = Server::new();
    let get = offering_tasks("tasks/get", &json!({"taskId":"w9"}));
    let unknown = answered(&server, &headers("tasks/get", Some("w9")), &get).await;
    assert_eq!(code(&unknown), Code::InvalidParams);
}

#[tokio::test]
async fn an_unverified_chat_question_is_refused_before_reading_the_arguments() {
    use protocol::capability::{Capabilities, Claimed};
    use protocol::model::{RunCapabilities, RunId};

    let server = Server::new();
    let name = protocol::worker::ASK_QUESTION;
    let args = json!({"name":name,"arguments":{"question_run":1,"threadId":"main"}});
    let head = headers("tools/call", Some(name));
    let bytes = request("tools/call", &args);
    let mut session = server.hub.session_get("s".into()).await.unwrap();
    let run = RunId::new(1);
    for (claimed, asserted) in [(false, Some(run)), (true, None), (true, Some(RunId::new(2)))] {
        let mut claims = Capabilities::default();
        claims.asking.chat_questions = claimed.then_some(Claimed {});
        session.agent_capabilities = Some(RunCapabilities::new(run, claims));
        let caller = Caller { hub: &server.hub, link: &server.link, session: &session, key: "call".into() };
        let Reply::Answer(result) = wire::serve(&caller, &head, &bytes, asserted).await else { panic!() };
        let error = super::support::problem(&result.outcome.unwrap());
        assert_eq!(error["message"], protocol::worker::ASK_PARENT);
    }
}
