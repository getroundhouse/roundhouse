use serde_json::json;

use super::*;
use crate::hub::tools::mcp::pull_requests;

pub(super) const CONTROLS: [&str; 14] = [
    "change_workspace",
    "change_chat",
    "stop_chat",
    "close_chat",
    "reopen_chat",
    "archive_workspace",
    "archive_self_after_turn",
    "cancel_self_archive",
    "restore_workspace",
    "create_workspace_section",
    "rename_workspace_section",
    "remove_workspace_section",
    "reorder_workspace_section",
    "move_workspace_to_section",
];

/// Alike whether the client takes tasks, since none of them starts one.
#[tokio::test]
async fn the_tools_listed_are_the_ones_it_answers() {
    let server = Server::new();

    let answer = answered(&server, &headers("tools/list", None), &offering_tasks("tools/list", &json!({}))).await;
    let without_tasks = answered(&server, &headers("tools/list", None), &request("tools/list", &json!({}))).await;
    let mut all = vec![
        pull_requests::READ,
        follows::CHAT,
        follows::FOLLOW,
        follows::STOP,
        diff_comments::NAME,
        proposals::PROPOSE,
        proposals::REVISE,
        proposals::WITHDRAW,
        proposals::GET,
        proposals::ANSWER,
        questions::ANSWER,
        project::NAME,
        project::CONFIGURE,
        hub::GET,
        hub::CONFIGURE,
        "list_projects",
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
        workspaces::START,
        workspaces::chat::NAME,
        "prompt_chat",
        "change_chat_queue",
    ];
    all.extend(CONTROLS);
    all.extend([computers::LIST, computers::RUN, computers::WATCH, computers::STOP]);
    assert_eq!(names(&answer), all);
    assert_eq!(answer.to_json()["result"]["tools"], without_tasks.to_json()["result"]["tools"]);
    for name in all {
        assert!(Tool::named(name).is_some(), "{name} is answered");
    }
}

#[tokio::test]
async fn a_tool_that_only_reads_says_so() {
    let server = Server::new();
    let answer = answered(&server, &headers("tools/list", None), &request("tools/list", &json!({}))).await;
    for tool in answer.to_json()["result"]["tools"].as_array().unwrap() {
        let changes = [
            follows::CHAT,
            follows::FOLLOW,
            follows::STOP,
            proposals::PROPOSE,
            proposals::REVISE,
            proposals::WITHDRAW,
            proposals::ANSWER,
            questions::ANSWER,
            project::CONFIGURE,
            hub::CONFIGURE,
            workspaces::START,
            workspaces::chat::NAME,
            "prompt_chat",
            "change_chat_queue",
            computers::RUN,
            computers::STOP,
        ];
        let reads = !changes.into_iter().chain(CONTROLS).any(|name| tool["name"] == *name);
        assert_eq!(tool["annotations"]["readOnlyHint"], reads, "wrong readOnlyHint for {}", tool["name"]);
    }
}

#[tokio::test]
async fn instructions_are_the_same_with_and_without_tasks() {
    let server = Server::new();
    let discover_with =
        answered(&server, &headers("server/discover", None), &offering_tasks("server/discover", &json!({}))).await;
    let discover_without =
        answered(&server, &headers("server/discover", None), &request("server/discover", &json!({}))).await;

    let instructions = |answer: &Answer| answer.to_json()["result"]["instructions"].clone();
    assert_eq!(instructions(&discover_with), instructions(&discover_without));
    assert!(instructions(&discover_with).as_str().unwrap_or_default().contains("following them"));
}

#[tokio::test]
async fn each_roundhouse_tool_has_an_output_schema_and_both_versions_agree_on_shared_tools() {
    let server = Server::new();
    let current = answered(&server, &headers("tools/list", None), &request("tools/list", &json!({}))).await.to_json();
    let legacy = answered(&server, &said(), &body("tools/list", &json!({}))).await.to_json();
    let tools = current["result"]["tools"].as_array().unwrap();
    let older = legacy["result"]["tools"].as_array().unwrap();
    for tool in tools.iter().chain(older) {
        assert_eq!(tool["outputSchema"]["type"], "object", "{}", tool["name"]);
    }
    let forced = tools.iter().filter(|tool| tool["inputSchema"]["properties"]["force"]["type"] == "boolean");
    assert_eq!(
        forced.map(|tool| tool["name"].as_str().unwrap()).collect::<Vec<_>>(),
        ["close_chat", "archive_workspace"]
    );
    for tool in tools {
        if matches!(tool["name"].as_str(), Some("get_workspace" | "get_chat")) {
            assert!(tool["inputSchema"].get("required").is_none(), "{} should work without a link", tool["name"]);
        }
        if tool["name"] != pull_requests::READ {
            let other = older.iter().find(|t| t["name"] == tool["name"]).unwrap();
            for key in ["inputSchema", "outputSchema"] {
                assert_eq!(tool[key], other[key], "{}", tool["name"]);
            }
        }
    }
}

fn names(answer: &Answer) -> Vec<String> {
    let tools = answer.to_json()["result"]["tools"].clone();
    let tools = tools.as_array().cloned().unwrap_or_default();
    tools.iter().map(|tool| tool["name"].as_str().unwrap_or_default().to_string()).collect::<Vec<_>>()
}

#[tokio::test]
async fn the_worker_can_recognize_both_lists_for_live_discovery() {
    use protocol::worker::catalog::fingerprint;

    use crate::hub::Hub;

    let server = Server::new();
    let caller = server.caller(&"s".into(), "list");
    let catalog = Hub::tool_catalog();
    assert_ne!(catalog.tools, catalog.with_questions);
    let head = headers("tools/list", None);
    let bytes = request("tools/list", &json!({}));
    for questions in [true, false] {
        let run = questions.then_some(caller.from.run);
        let Reply::Answer(answer) = wire::serve(&caller, &head, &bytes, run).await else { panic!() };
        let tools = &answer.outcome.unwrap()["tools"];
        let expected = catalog.for_run(questions);
        assert_eq!(fingerprint(tools), expected);
        let mut edited = tools.clone();
        edited[0]["inputSchema"]["description"] = json!("New instructions");
        assert_ne!(fingerprint(&edited), expected);
    }
}
