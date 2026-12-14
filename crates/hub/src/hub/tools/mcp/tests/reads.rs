use protocol::client::ErrorCode;
use protocol::worker::{ForwardMcp, WorkerAsk};
use serde_json::{Value, json};

use super::*;

#[tokio::test]
async fn either_mcp_version_gives_both_representations_of_the_same_complete_object() {
    let server = Server::new();
    for name in ["list_workspaces", "get_transcript", "get_project", "get_diff_comments"] {
        let params = json!({"name":name,"arguments":{"toolSummary":"Reading"}});
        for (head, call) in
            [(headers("tools/call", Some(name)), request("tools/call", &params)), (said(), body("tools/call", &params))]
        {
            let reply = server.forward(&crate::hub::new_id(), head, &call).await;
            let result = &reply["result"];
            assert_eq!(result["isError"], false, "{result}");
            let record = &result["structuredContent"];
            assert_eq!(result["content"], json!([{"type":"text","text":record.to_string()}]));
            if name == "get_transcript" {
                assert_eq!(record, &json!({"chat":"roundhouse://chat/s","turns":[]}));
            }
            if name == "list_workspaces" {
                assert_eq!(record["total"], 1);
            }
        }
    }
}

#[tokio::test]
async fn wrong_links_and_invalid_windows_are_refused() {
    let server = Server::new();
    for (name, args, code) in [
        ("get_chat", json!({"turns":1}), "unexpected_input"),
        ("get_workspace", json!({"workspace":"roundhouse://follow/f"}), "wrong_link_kind"),
        ("get_chat", json!({"chat":"roundhouse://chat/s/question/a"}), "wrong_link_kind"),
        ("search_transcript", json!({}), "invalid_input"),
        ("search_transcript", json!({"query":"    "}), "invalid_input"),
        ("search_transcript", json!({"query":"x".repeat(1001)}), "invalid_input"),
        ("search_transcript", json!({"query":"x","kind":"thinking"}), "invalid_input"),
        ("search_transcript", json!({"query":"x","from":"tool"}), "invalid_input"),
        ("search_transcript", json!({"query":"x","until":"yesterday"}), "invalid_input"),
        ("search_transcript", json!({"query":"x","before":1}), "invalid_input"),
        (
            "search_transcript",
            json!({"query":"x","since":"2026-01-01T00:00:00Z","until":"2025-01-01T00:00:00Z"}),
            "invalid_input",
        ),
        (
            "search_transcript",
            json!({"query":"x","before":{"at":"2026-01-01T00:00:00.000Z","chat":"roundhouse://chat/s","seq":0}}),
            "invalid_input",
        ),
        ("search_transcript", json!({"query":"x","chat":"roundhouse://workspace/w"}), "wrong_link_kind"),
        (
            "search_transcript",
            json!({"query":"x","chat":"roundhouse://chat/c","workspace":"roundhouse://workspace/w"}),
            "invalid_input",
        ),
        ("get_transcript", json!({"chat":"id"}), "invalid_link"),
        ("get_transcript", json!({"turns":21}), "invalid_input"),
        ("get_transcript", json!({"before":0}), "invalid_input"),
        ("get_transcript", json!({"view":null}), "invalid_input"),
        ("get_transcript", json!({"view":"summary"}), "invalid_input"),
        ("get_transcript", json!({"view":{"expanded":null}}), "invalid_input"),
        ("get_transcript", json!({"passages":true}), "unexpected_input"),
        ("list_workspaces", json!({"status":["archived"]}), "invalid_input"),
        (
            "get_workspace_diff",
            json!({"workspace":"roundhouse://workspace/w","after":{"base_commit":"c","paths_read":2}}),
            "invalid_input",
        ),
        ("get_proposal", json!({"proposal":"old-id"}), "invalid_link"),
        ("start_chat", json!({"prompt":"read","repository":"repo"}), "invalid_input"),
        ("start_chat", json!({"prompt":"read","workspace":"roundhouse://chat/s"}), "invalid_input"),
        ("start_chat", json!({}), "invalid_input"),
        ("start_workspace", json!({"prompt":"read","unexpected":true}), "invalid_input"),
        ("stop_following", json!({"follow":"wrong"}), "invalid_input"),
        ("follow_pull_requests", json!({"pull_requests":[1],"until":"invalid"}), "invalid_input"),
        ("list_workspaces", json!({"toolSummary":42}), "unexpected_input"),
    ] {
        let call = body("tools/call", &json!({"name":name,"arguments":args}));
        let result = &answered(&server, &said(), &call).await.to_json()["result"];
        assert_eq!(result["isError"], true, "{result}");
        assert!(result.get("structuredContent").is_none());
        let problem: Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(problem["code"], code);
    }
}

#[tokio::test]
async fn the_worker_cannot_forward_as_another_workspaces_chat_or_reach_another_project() {
    let server = Server::new();
    let hub = &server.hub;
    hub.store.add_project(&"site".into(), &"repo-site".into(), "site", "/site", 0).unwrap();
    let mut w = protocol::fixtures::workspace("foreign");
    w.project_id = "site".into();
    hub.store.insert_workspace(&w, &crate::store::WorkspacePlacement::local_checkout("/site"), None).unwrap();
    let list = ForwardMcp {
        headers: said(),
        key: "k".into(),
        body: String::from_utf8(body("tools/list", &json!({}))).unwrap(),
    };
    let refused = hub.answer_ask(&w.id, &server.link, "s".into(), WorkerAsk::ForwardMcp(list)).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::NotFound);

    let mut errors = Vec::new();
    for name in ["foreign", "missing"] {
        let call = body(
            "tools/call",
            &json!({"name":"get_workspace","arguments":{"workspace":format!("roundhouse://workspace/{name}")}}),
        );
        let answer = server.forward(name, said(), &call).await;
        let result = &answer["result"];
        assert_eq!(result["isError"], true);
        let message = result["content"][0]["text"].as_str().unwrap();
        assert_eq!(serde_json::from_str::<Value>(message).unwrap()["code"], "not_found");
        assert!(!message.contains(name));
        errors.push(message.to_string());
    }
    assert_eq!(errors[0], errors[1]);

    let call = body(
        "tools/call",
        &json!({"name":"start_chat","arguments":{"prompt":"read","workspace":"roundhouse://workspace/foreign"}}),
    );
    assert_eq!(server.forward("new", said(), &call).await["result"]["isError"], true);
    assert!(hub.store.list_sessions(&w.id).unwrap().is_empty());
}

#[tokio::test]
async fn roundhouse_cannot_call_the_browsers_tools() {
    let server = Server::new();
    let params = json!({"name":"navigate","arguments":{"url":"https://example.org/"}});
    for (head, call) in [
        (headers("tools/call", Some("navigate")), request("tools/call", &params)),
        (said(), body("tools/call", &params)),
    ] {
        let answer = answered(&server, &head, &call).await;
        assert_eq!(code(&answer), Code::InvalidParams);
    }
}
