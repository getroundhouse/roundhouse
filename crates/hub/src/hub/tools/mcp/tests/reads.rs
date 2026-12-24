use protocol::client::ErrorCode;
use protocol::model::WorkspaceStatus;
use protocol::worker::{ForwardMcp, WorkerAsk};
use serde_json::{Value, json};

use super::*;

#[tokio::test]
async fn either_mcp_version_gives_both_representations_of_the_same_complete_object() {
    let server = Server::new();
    for name in [
        "get_model_scale",
        "get_model_catalog",
        "list_workspaces",
        "get_workspace",
        "get_transcript",
        "get_diagnostics",
        "get_telemetry_schema",
        "get_project",
        "get_diff_comments",
    ] {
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
            if name == "get_workspace" {
                assert_eq!(record["workspace"], "roundhouse://workspace/w");
                assert_eq!(record["chats"][0]["chat"], "roundhouse://chat/s");
            }
        }
    }
}

#[tokio::test]
async fn model_reads_reject_invalid_filters_destinations_and_cursors() {
    let server = Server::new();
    for (name, args, code) in [
        ("get_model_catalog", json!({"agent":"unknown"}), "invalid_input"),
        ("get_model_catalog", json!({"after":0}), "invalid_input"),
        ("get_model_scale", json!({"after":999}), "invalid_input"),
        ("get_model_scale", json!({"agent":"claude"}), "unexpected_input"),
        ("get_model_scale", json!({"provider":"unknown"}), "invalid_input"),
        ("get_model_scale", json!({"workspace":"roundhouse://workspace/w","provider":"local"}), "invalid_input"),
        (
            "get_model_catalog",
            json!({"workspace":"roundhouse://workspace/w","project":"roundhouse://project/r"}),
            "invalid_input",
        ),
    ] {
        let call = body("tools/call", &json!({"name":name,"arguments":args}));
        let result = &answered(&server, &said(), &call).await.to_json()["result"];
        assert_eq!(support::problem(result)["code"], code, "{name} {args}");
    }
}

#[tokio::test]
async fn wrong_links_and_invalid_windows_are_refused() {
    let server = Server::new();
    for (name, args, code) in [
        ("get_chat", json!({"turns":1}), "unexpected_input"),
        ("get_diagnostics", json!({"sample":"worker"}), "unexpected_input"),
        ("get_workspace", json!({"workspace":null}), "invalid_input"),
        ("get_workspace", json!({"workspace":"roundhouse://proposal/p"}), "wrong_link_kind"),
        ("get_workspace_diff", json!({}), "invalid_input"),
        ("get_chat", json!({"chat":"roundhouse://chat/s/question/a"}), "invalid_link"),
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
        ("list_workspaces", json!({"chats":"closed"}), "invalid_input"),
        ("list_workspaces", json!({"chats":true}), "invalid_input"),
        ("list_workspaces", json!({"chats":{"all":null}}), "invalid_input"),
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
        assert_eq!(support::problem(result)["code"], code, "{name} {args}");
    }
}

#[tokio::test]
async fn a_worker_can_read_another_project_but_cannot_forward_as_another_workspaces_chat() {
    let server = Server::new();
    let hub = &server.hub;
    hub.store.add_project(&"site".into(), &"repo-site".into(), "site", "/site", 0).unwrap();
    let mut w = protocol::fixtures::workspace("foreign");
    w.project_id = "site".into();
    hub.store.insert_workspace(&w, &crate::store::WorkspacePlacement::local_checkout("/site"), None).unwrap();
    let list = ForwardMcp {
        question_run: None,
        headers: said(),
        key: "k".into(),
        body: String::from_utf8(body("tools/list", &json!({}))).unwrap(),
    };
    let refused = hub.answer_ask(&w.id, &server.link, "s".into(), WorkerAsk::ForwardMcp(list)).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::NotFound);

    let call = |name| {
        body(
            "tools/call",
            &json!({"name":"get_workspace","arguments":{"workspace":format!("roundhouse://workspace/{name}")}}),
        )
    };
    let read = server.forward("read", said(), &call("foreign")).await;
    assert_eq!(read["result"]["structuredContent"]["project_name"], "site", "{read}");
    let missing = server.forward("missing", said(), &call("missing")).await;
    assert_eq!(support::problem(&missing["result"])["code"], "not_found");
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

pub(super) async fn read(server: &Server, name: &str, args: &Value) -> Value {
    let params = json!({"name":name,"arguments":args});
    let reply = server.forward(&crate::hub::new_id(), said(), &body("tools/call", &params)).await;
    assert_eq!(reply["result"]["isError"], false, "{reply}");
    reply["result"]["structuredContent"].clone()
}

#[tokio::test]
async fn the_same_chat_choices_apply_before_and_after_archiving_a_workspace() {
    let server = Server::new();
    let open = server.foreign_chat();
    let mut workspace = server.hub.store.get_workspace(&open.workspace_id).unwrap();
    let mut closed = crate::store::tests::idle_session(0);
    closed.session.id = "closed".into();
    closed.session.workspace_id = open.workspace_id;
    closed.session.closed_at_ms = Some(22);
    server.hub.store.insert_session(&closed, None).unwrap();

    let target = json!({"workspace":"roundhouse://workspace/elsewhere"});
    for archived in [false, true] {
        let mut args = json!({"project":"roundhouse://project/other"});
        if archived {
            workspace.status = WorkspaceStatus::Archived;
            server.hub.store.seed_update_workspace(&workspace).unwrap();
            let hidden = read(&server, "list_workspaces", &json!({"project":args["project"],"chats":"all"})).await;
            assert_eq!(hidden["total"], 0);
            args["archived"] = json!(true);
        }
        let detail = read(&server, "get_workspace", &target).await;
        let default = read(&server, "list_workspaces", &args).await;
        assert_eq!(default["workspaces"][0]["chats"], json!([detail["chats"][0]]));
        args["chats"] = json!("open");
        assert_eq!(read(&server, "list_workspaces", &args).await, default);
        args["chats"] = json!("all");
        let list = read(&server, "list_workspaces", &args).await;
        let chats = &list["workspaces"][0]["chats"];
        assert_eq!(chats, &detail["chats"]);
        assert_eq!(chats[1]["status"], "closed");
        assert_eq!(chats[1]["closed_at"], "1970-01-01T00:00:00.022Z");
        args["status"] = json!(["idle"]);
        assert_eq!(read(&server, "list_workspaces", &args).await, list);
    }
}

#[tokio::test]
async fn a_project_without_workspaces_can_be_found_even_when_another_has_the_same_name() {
    let server = Server::new();
    server.foreign_chat();
    server.hub.store.add_project(&"empty".into(), &"repo-empty".into(), "Site", "/empty", 0).unwrap();

    let projects = read(&server, "list_projects", &json!({})).await;
    assert_eq!(
        projects["projects"],
        json!([
            {"name":"Site","project":"roundhouse://project/empty","current":false,"repositories":["Site"]},
            {"name":"Site","project":"roundhouse://project/other","current":false,"repositories":["Site"]},
            {"name":"repo","project":"roundhouse://project/r","current":true,"repositories":["repo"]}
        ])
    );
    let first = &projects["projects"][0]["project"];
    let next = read(&server, "list_projects", &json!({"after":first})).await;
    assert_eq!(next["projects"].as_array().unwrap(), &projects["projects"].as_array().unwrap()[1..]);
    let args = json!({"project":first});
    let empty = read(&server, "list_workspaces", &args).await;
    assert_eq!(empty, json!({"total":0,"matched":0,"workspaces":[]}));
}

#[tokio::test]
async fn a_project_filter_takes_one_project_link_and_excludes_other_targets() {
    let server = Server::new();
    for (name, args, code) in [
        ("list_projects", json!({"after":"roundhouse://project/missing"}), "invalid_input"),
        ("list_workspaces", json!({"project":false}), "invalid_input"),
        ("list_workspaces", json!({"project":"roundhouse://project/missing"}), "not_found"),
        (
            "search_transcript",
            json!({"query":"x","project":"roundhouse://project/r","chat":"roundhouse://chat/s"}),
            "invalid_input",
        ),
        ("list_workspaces", json!({"project_id":"r"}), "unexpected_input"),
        ("list_projects", json!({"after":"roundhouse://workspace/w"}), "wrong_link_kind"),
        (
            "search_transcript",
            json!({"query":"x","project":"roundhouse://project/r","workspace":"roundhouse://workspace/w"}),
            "invalid_input",
        ),
    ] {
        let call = body("tools/call", &json!({"name":name,"arguments":args}));
        let result = &answered(&server, &said(), &call).await.to_json()["result"];
        assert_eq!(support::problem(result)["code"], code, "{name} {args}");
    }
}

#[tokio::test]
async fn a_project_name_or_partial_id_never_selects_a_project() {
    let server = Server::new();
    server.foreign_chat();
    for (id, code, start_code) in [
        ("Site", "invalid_link", "invalid_input"),
        ("other", "invalid_link", "invalid_input"),
        ("roundhouse://workspace/other", "wrong_link_kind", "invalid_input"),
        ("roundhouse://project/oth", "not_found", "refused"),
        ("roundhouse://project/Site", "not_found", "refused"),
    ] {
        for (name, args) in [
            ("list_workspaces", json!({"project":id})),
            ("search_transcript", json!({"query":"find","project":id})),
            ("start_workspace", json!({"prompt":"try","project":id})),
        ] {
            let call = body("tools/call", &json!({"name":name,"arguments":args}));
            let reply = server.forward(&crate::hub::new_id(), said(), &call).await;
            let error = support::problem(&reply["result"]);
            assert_eq!(error["code"], if name == "start_workspace" { start_code } else { code }, "{name} {id}");
        }
    }
    assert_eq!(server.hub.store.list_workspaces(true).unwrap().len(), 2);
}

#[tokio::test]
async fn workspace_lists_and_transcript_search_cover_the_hub_or_one_selected_project() {
    let server = Server::new();
    let chat = server.foreign_chat();
    for id in [chat.id, "s".into()] {
        server.hub.store.seed_events(&id, &[(1, protocol::fixtures::events::user_prompt("hello"))]).unwrap();
    }

    let all = read(&server, "list_workspaces", &json!({})).await;
    assert_eq!(all["matched"], 2);
    let rows = all["workspaces"].as_array().unwrap();
    let other = rows.iter().find(|w| w["project"] == "roundhouse://project/other").unwrap();
    assert_eq!(other["project_name"], "Site");
    assert_eq!(other["repository"], "Site");
    assert_eq!(other["chats"][0]["chat"], "roundhouse://chat/foreign");
    let one = read(&server, "list_workspaces", &json!({"project":other["project"]})).await;
    assert_eq!(one, json!({"total":1,"matched":1,"workspaces":[other]}));
    let home = read(&server, "list_workspaces", &json!({"project":"roundhouse://project/r"})).await;
    assert_eq!(home["workspaces"][0]["repository"], "repo");

    for query in ["he", "hello"] {
        let all = read(&server, "search_transcript", &json!({"query":query})).await;
        let hits = all["hits"].as_array().unwrap();
        assert_eq!(hits.len(), 2);
        let hit = hits.iter().find(|h| h["project_name"] == "Site").unwrap();
        assert_eq!(hit["project"], "roundhouse://project/other");
        assert_eq!(hit["chat"], other["chats"][0]["chat"]);
        let one = read(&server, "search_transcript", &json!({"query":query,"project":hit["project"]})).await;
        assert_eq!(one["hits"], json!([hit]));
    }
}
