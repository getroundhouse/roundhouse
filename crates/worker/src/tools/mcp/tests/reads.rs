use protocol::client::{ApiError, ErrorCode};
use protocol::worker::reads::{TranscriptRead, WorkspacesListed};
use protocol::worker::{AskReply, WorkerAsk};
use serde_json::{Value, json};

use super::legacy::{body, said};
use super::support::{answered, asks, headers, hub_answers, request};

#[tokio::test]
async fn either_mcp_version_gives_both_representations_of_the_same_complete_object() {
    let (asks, mut sent) = asks();
    for (name, reply) in [
        (
            "list_workspaces",
            AskReply::WorkspacesListed(WorkspacesListed { total: 0, matched: 0, remaining: 0, workspaces: vec![] }),
        ),
        (
            "get_transcript",
            AskReply::TranscriptRead(TranscriptRead { chat: "s".into(), title: None, turns: vec![], earlier: false }),
        ),
    ] {
        let params = json!({"name":name,"arguments":{}});
        for (head, call) in
            [(headers("tools/call", Some(name)), request("tools/call", &params)), (said(), body("tools/call", &params))]
        {
            let (answer, asked) =
                tokio::join!(answered(&asks, &head, &call), hub_answers(&asks, &mut sent, Ok(reply.clone())));
            let result = &answer.to_json()["result"];
            assert_eq!(result["isError"], false);
            let content = result["content"].as_array().unwrap();
            assert_eq!(content.len(), 1);
            let record = &result["structuredContent"];
            assert_eq!(content[0], json!({"type":"text","text":record.to_string()}));
            if let WorkerAsk::ReadTranscript(r) = asked {
                assert_eq!(
                    (r.window.chat.as_str(), r.window.turns, r.window.before, r.passages),
                    ("s", 1, None, false)
                );
                assert_eq!(record, &json!({"chat":"roundhouse://chat/s","turns":[]}));
            } else {
                assert!(matches!(asked, WorkerAsk::ListWorkspaces(_)));
                assert_eq!(record, &json!({"total":0,"matched":0,"workspaces":[]}));
            }
        }
    }
}

#[tokio::test]
async fn wrong_links_and_invalid_windows_are_refused_before_asking_the_hub() {
    let (asks, mut sent) = asks();
    for (name, args, code) in [
        ("get_chat", json!({"turns":1}), "unexpected_input"),
        ("get_workspace", json!({"workspace":"roundhouse://follow/f"}), "wrong_link_kind"),
        ("get_chat", json!({"chat":"roundhouse://chat/s/question/a"}), "wrong_link_kind"),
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
        ("start_workspace", json!({"prompt":"read","unexpected":true}), "invalid_input"),
        ("stop_following", json!({"follow":"wrong"}), "invalid_input"),
        ("follow_pull_requests", json!({"pull_requests":[1],"until":"invalid"}), "invalid_input"),
        ("list_workspaces", json!({"toolSummary":42}), "unexpected_input"),
    ] {
        let call = body("tools/call", &json!({"name":name,"arguments":args}));
        let result = &answered(&asks, &said(), &call).await.to_json()["result"];
        assert_eq!(result["isError"], true, "{result}");
        assert!(result.get("structuredContent").is_none());
        let problem: Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(problem["code"], code);
        assert!(sent.try_recv().is_err());
    }
}

#[tokio::test]
async fn missing_targets_and_old_hubs_do_not_disclose_hub_errors() {
    let (asks, mut sent) = asks();
    let call = body("tools/call", &json!({"name":"get_chat","arguments":{}}));
    let head = said();
    for (code, expected) in [(ErrorCode::Unsupported, "unsupported"), (ErrorCode::NotFound, "not_found")] {
        let error = ApiError::new(code, "private");
        let (answer, _) = tokio::join!(answered(&asks, &head, &call), hub_answers(&asks, &mut sent, Err(error)));
        let result = &answer.to_json()["result"];
        let message = result["content"][0]["text"].as_str().unwrap();
        assert_eq!(serde_json::from_str::<Value>(message).unwrap()["code"], expected);
        assert!(!message.contains("private"));
    }
}
