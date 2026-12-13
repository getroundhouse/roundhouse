use serde_json::json;

use super::legacy::{body, said};
use super::support::{answered, asks, headers, offering_tasks, request};
use super::*;
use crate::tools::pull_requests;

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
        "list_workspaces",
        "get_workspace",
        "get_workspace_diff",
        "get_chat",
        "get_transcript",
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
async fn both_versions_advertise_the_same_schemas_for_reads_and_proposals() {
    let (asks, _) = asks();
    let current = answered(&asks, &headers("tools/list", None), &request("tools/list", &json!({}))).await.to_json();
    let legacy = answered(&asks, &said(), &body("tools/list", &json!({}))).await.to_json();
    let tools = current["result"]["tools"].as_array().unwrap();
    let older = legacy["result"]["tools"].as_array().unwrap();
    for tool in tools {
        let name = tool["name"].as_str().unwrap();
        if matches!(
            Tool::named(name),
            Some(Tool::Read(_) | Tool::Propose | Tool::Revise | Tool::Withdraw | Tool::GetProposal)
        ) {
            let other = older.iter().find(|t| t["name"] == name).unwrap();
            for key in ["inputSchema", "outputSchema"] {
                assert_eq!(tool[key]["type"], "object", "{name} {key}");
                assert_eq!(tool[key], other[key], "{name} {key}");
            }
        }
    }
}
