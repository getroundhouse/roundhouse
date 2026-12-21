use protocol::attachment::{Attachment, AttachmentBytes, MediaType, NewAttachment};
use protocol::event::EventBody;
use protocol::link::Link;
use protocol::model::{AgentKind, Seq, StartedBy};
use protocol::prompt::PromptFrom;
use protocol::worker::{ReadToolFiles, ToolFile, ToolFileKind, ToolFiles, WorkerRequest, WorkerResponse};
use serde_json::json;

use super::*;
use crate::hub::stand_in_workers::{TIMEOUT, hub_with_stand_in_workers};
use crate::hub::tests::hub_in_again;
use crate::worker_link::WorkerLink;

fn in_worktree() -> Server {
    let server = Server::new();
    let mut workspace = server.hub.store.get_workspace(&"w".into()).unwrap();
    workspace.path = Some("/ws".into());
    server.hub.store.seed_update_workspace(&workspace).unwrap();
    server
}

pub(super) fn with_log() -> std::sync::Arc<WorkerLink> {
    WorkerLink::answering(|request| {
        let WorkerRequest::ReadToolFiles(ReadToolFiles { session_id, paths, kind: ToolFileKind::Required, .. }) =
            request
        else {
            panic!("expected a request for files")
        };
        assert_eq!(session_id.as_str(), "s");
        assert_eq!(paths, ["parser.log"]);
        let attachment =
            Attachment { id: "log".into(), name: "parser.log".into(), media_type: MediaType::Text, size_bytes: 4 };
        let contents = NewAttachment { attachment, data: AttachmentBytes::new(b"oops".to_vec()) };
        let files = vec![ToolFile { path: "parser.log".into(), contents }];
        Some(Ok(WorkerResponse::ToolFiles(ToolFiles { files })))
    })
}

#[tokio::test]
async fn two_requests_naming_the_same_call_start_one_chat_with_its_settings_and_files() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    hub.store.add_project(&"site".into(), &"repo-site".into(), "site", "/site", 0).unwrap();
    let target = hub.workspace_create("site".into(), None, None, None).await.unwrap();
    let server = Server { hub, dir, link: with_log() };
    let args = json!({
        "prompt": "Review the parser",
        "workspace": Link::Workspace(target.id.clone()).to_string(),
        "selection_id": "claude/sonnet/low/standard", "mode": "plan", "files": ["parser.log"],
    });
    let call =
        body("tools/call", &json!({"name":"start_chat","arguments":args,"_meta":{"claudecode/toolUseId":"call"}}));
    let (one, two) = tokio::join!(server.forward("first", said(), &call), server.forward("second", said(), &call));
    assert_eq!(one, two);
    let result = &one["result"];
    assert_eq!(result["isError"], false, "{result}");
    let store = &server.hub.store;
    let chats = store.list_sessions(&target.id).unwrap();
    let [chat] = chats.as_slice() else { panic!("expected one chat") };
    let record = json!({"chat": Link::Session(chat.id.clone()).to_string(),"following":false});
    assert_eq!(result["structuredContent"], record);
    assert_eq!(result["content"][0]["text"], record.to_string());
    assert_eq!(chat.agent, AgentKind::Claude);
    assert_eq!(chat.mode, protocol::fixtures::plan_mode());
    assert_eq!(chat.effort, protocol::capability::settings::Effort::Low);
    assert_eq!(chat.started_by, StartedBy::Session { session_id: "s".into(), call: Some("call".into()) });
    assert_eq!(store.get_workspace(&target.id).unwrap().user_active_at_ms, target.user_active_at_ms);
    waiting::task::until(TIMEOUT, "the agent to get the prompt", || !asked.prompts_given(&chat.id).is_empty()).await;
    assert_eq!(asked.prompts_given(&chat.id).len(), 1);
    let events = store.read_events(&chat.id, Seq::FIRST, 100, u64::MAX, false).unwrap();
    let (prompt, from) = events
        .into_iter()
        .find_map(|event| {
            let EventBody::UserPrompt { prompt, from, .. } = event.body else { return None };
            Some((prompt, from))
        })
        .unwrap();
    assert_eq!(prompt.text, "Review the parser");
    assert_eq!(from, PromptFrom::Session { session: "s".into() });
    assert_eq!(prompt.files[0].name, "parser.log");
    assert_eq!(
        asked.requests(|r| {
            let WorkerRequest::AttachmentWrite(w) = r else { return None };
            Some(w.data.as_slice().to_vec())
        }),
        [b"oops".to_vec()]
    );
}

#[tokio::test]
async fn a_retry_in_this_workspace_finds_the_chat_before_reading_its_files_again() {
    let mut server = in_worktree();
    server.link = with_log();
    let call = |text| {
        body(
            "tools/call",
            &json!({"name":"start_chat","arguments":{"prompt":text,"model_scale_level":1,"files":["parser.log"],"follow":true}}),
        )
    };
    let one = server.forward("key", said(), &call("Review")).await;
    assert_eq!(one["result"]["isError"], false, "{one}");
    let started = &one["result"]["structuredContent"];
    assert_eq!(started["following"], true);
    let follows = server.hub.store.get_session(&"s".into()).unwrap().session.follows;
    assert_eq!(follows.len(), 1);
    assert_eq!(started["follow_id"], follows[0].id.as_str());
    let protocol::model::FollowOf::Chat { session } = &follows[0].of else { panic!("expected a chat follow") };
    let reviewer = server.hub.store.get_session(session).unwrap().session;
    assert_eq!(reviewer.workspace_id.as_str(), "w");
    assert!(reviewer.mode.is_full_access());
    server.hub.store.call_off_session_follow(&"s".into(), &follows[0].id, 5).unwrap().unwrap();
    drop(server.hub);
    server.hub = hub_in_again(server.dir.path());
    server.link = WorkerLink::unconnected();
    assert_eq!(server.forward("key", said(), &call("Review")).await, one);
    assert_eq!(server.forward("key", said(), &call("Different")).await["result"]["isError"], true);
    assert_eq!(server.hub.store.list_sessions(&"w".into()).unwrap().len(), 2);
    assert!(server.hub.store.get_session(&"s".into()).unwrap().session.follows.is_empty());
}

#[tokio::test]
async fn an_unavailable_model_or_file_leaves_no_chat() {
    let server = in_worktree();
    for args in [
        json!({"prompt":" ","model_scale_level":1}),
        json!({"prompt":"Go","model":"missing"}),
        json!({"prompt":"Go","model_scale_level":1,"files":["missing"]}),
        json!({"prompt":"Go","follow":"true"}),
    ] {
        let call = body("tools/call", &json!({"name":"start_chat","arguments":args}));
        let answer = server.forward(&crate::hub::new_id(), said(), &call).await;
        assert_eq!(answer["result"]["isError"], true, "{answer}");
    }
    assert_eq!(server.hub.store.list_sessions(&"w".into()).unwrap().len(), 1);
}
