use protocol::attachment::{Attachment, AttachmentBytes, MediaType, NewAttachment};
use protocol::capability::approvals::ModeChoice;
use protocol::capability::settings::Effort;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{AgentKind, Follow, ModelName, StartedBy, Workspace, WorkspaceStatus};
use protocol::worker::{Ask as _, AskAnswer, AskId, AskOutcome, AskReply, StartWorkspace, WorkspaceStarted};

use crate::keeps_its_form;

const FOLLOW: &str = r#"{"id":"f-1","session_id":"s","workspace_id":"w","call":"toolu_01AbC","started_at_ms":1,"told_by":"queue","kind":"start","workspace":"w-lisbon"}"#;

fn follow() -> Follow {
    Follow { call: Some("toolu_01AbC".into()), ..protocol::fixtures::start_follow("f-1", "w-lisbon") }
}

/// With only the prompt and its key, as an agent that leaves every choice to the hub asks, and with each choice made
/// and a file.
#[test]
fn starting_a_workspace_keeps_its_form() {
    let least = StartWorkspace {
        follow_chat: false,
        prompt: "Fix it".into(),
        attachments: Vec::new(),
        project_id: None,
        repository: None,
        agent: None,
        model: None,
        effort: None,
        mode: None,
        base_ref: None,
        provider: None,
        call: None,
        key: "k".into(),
    };
    let log = Attachment { id: "a1".into(), name: "parser.log".into(), media_type: MediaType::Text, size_bytes: 5 };
    let most = StartWorkspace {
        attachments: vec![NewAttachment { attachment: log, data: AttachmentBytes::new(b"hello".to_vec()) }],
        project_id: Some("p-1".into()),
        repository: Some("api".into()),
        agent: Some(AgentKind::Codex),
        model: Some(ModelName::named("gpt-5.5")),
        effort: Some(Effort::High),
        mode: Some(ModeChoice::Plan),
        base_ref: Some("origin/main".into()),
        provider: Some("local".into()),
        call: Some("toolu_01AbC".into()),
        ..least.clone()
    };

    keeps_its_form(&least.into_ask(), r#"{"method":"start_workspace","prompt":"Fix it","key":"k"}"#);
    keeps_its_form(
        &most.into_ask(),
        concat!(
            r#"{"method":"start_workspace","prompt":"Fix it","#,
            r#""attachments":[{"attachment":{"id":"a1","name":"parser.log","media_type":"text/plain","size_bytes":5},"#,
            r#""data":"aGVsbG8="}],"project_id":"p-1","repository":"api","agent":"codex","model":"gpt-5.5","#,
            r#""effort":"high","mode":"plan","base_ref":"origin/main","provider":"local","call":"toolu_01AbC","#,
            r#""key":"k"}"#,
        ),
    );
}

/// With the workspace being made, and without, as for an ask repeated once the workspace has gone.
#[test]
fn a_started_workspace_keeps_its_form() {
    let workspace = Workspace {
        status: WorkspaceStatus::Creating,
        started_by: StartedBy::Session { session_id: "s".into(), call: Some("toolu_01AbC".into()) },
        ..protocol::fixtures::workspace("w-lisbon")
    };
    let most = WorkspaceStarted { workspace: Some(workspace), follow: follow() };
    let least = WorkspaceStarted { workspace: None, follow: follow() };

    keeps_its_form(
        &AskReply::WorkspaceStarted(most),
        &format!(
            concat!(
                r#"{{"result":"workspace_started","workspace":{{"id":"w-lisbon","repo_id":"r","name":"w-lisbon","#,
                r#""branch":"w-lisbon","base_ref":null,"path":null,"status":"creating","provider":"local","#,
                r#""instance_id":"w-lisbon","created_at_ms":0,"#,
                r#""started_by":{{"by":"session","session_id":"s","call":"toolu_01AbC"}},"archived_at_ms":null,"#,
                r#""user_active_at_ms":null,"setup":{{"state":"succeeded"}},"port_base":55000,"rev":0,"title":null,"#,
                r#""title_source":"first_line"}},"follow":{follow}}}"#,
            ),
            follow = FOLLOW,
        ),
    );
    keeps_its_form(
        &AskReply::WorkspaceStarted(least),
        &format!(r#"{{"result":"workspace_started","follow":{FOLLOW}}}"#),
    );
}

/// A hub from before it could start workspaces reads the ask as one it doesn't know, and refuses it as it refuses any
/// such ask, which the worker reads as that refusal.
#[test]
fn an_older_hub_refuses_starting_a_workspace_as_unsupported() {
    let asked: protocol::worker::WorkerAsk =
        serde_json::from_str(r#"{"method":"a_newer_ask","prompt":"Fix it","key":"k"}"#).unwrap();
    assert_eq!(asked, protocol::worker::WorkerAsk::Unknown);

    let refused: AskAnswer =
        serde_json::from_str(r#"{"answer":5,"error":{"code":"unsupported","message":"no"}}"#).unwrap();
    let unsupported = ApiError::new(ErrorCode::Unsupported, "no");
    assert_eq!(refused, AskAnswer { answer: AskId::new(5), outcome: AskOutcome::Error(unsupported) });
}
