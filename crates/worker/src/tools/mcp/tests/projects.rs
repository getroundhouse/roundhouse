//! `get_project`, which a hub from before it refuses as it refuses any ask it doesn't know.

use protocol::client::{ApiError, ErrorCode};
use protocol::worker::WorkerAsk;
use serde_json::json;

use super::legacy::{body, said};
use super::support::{answered, asks, headers, hub_answers, request};
use super::*;

#[tokio::test]
async fn a_hub_from_before_get_project_is_said_to_need_updating_in_either_version_of_mcp() {
    let (asks, mut sent) = asks();
    let arguments = json!({ "name": project::NAME, "arguments": {} });
    let versions = [
        ("current", headers("tools/call", Some(project::NAME)), request("tools/call", &arguments)),
        ("legacy", said(), body("tools/call", &arguments)),
    ];

    for (version, headers, call) in versions {
        let refused = Err(ApiError::new(ErrorCode::Unsupported, "this hub, version 0.1.0, doesn't know that request"));

        let (answer, asked) = tokio::join!(answered(&asks, &headers, &call), hub_answers(&asks, &mut sent, refused));

        assert_eq!(asked, WorkerAsk::ReadProject, "{version}");
        let result = &answer.to_json()["result"];
        assert_eq!(result["isError"], true, "{version}");
        assert!(result.get("structuredContent").is_none());
        let error: serde_json::Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(error, json!({"code":"unsupported","message":"Update the hub to read this project."}), "{version}");
    }
}
