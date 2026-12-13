use std::path::Path;
use std::time::Duration;

use protocol::capability::approvals::ModeChoice;
use protocol::capability::settings::Effort;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{
    AgentKind, Follow, FollowEnd, FollowEnded, ModelName, SessionId, StartedBy, Workspace, WorkspaceStatus,
};
use protocol::worker::{AskAnswer, AskReply, StartWorkspace, WorkerAsk, WorkerFrame, WorkspaceStarted};
use serde_json::{Map, Value, json};
use tokio::sync::mpsc;

use super::super::calls::{START, arguments, definition, start};
use super::super::said::started;
use crate::asks::Asks;
use crate::tools::Caller;

pub(super) fn params(arguments: &Value) -> Map<String, Value> {
    json!({ "arguments": arguments }).as_object().unwrap().clone()
}

/// The chat `s`, whose worktree is `worktree`.
pub(super) fn caller(worktree: &Path) -> Caller {
    Caller {
        listings: tokio::sync::mpsc::channel(1).0,
        session_id: SessionId::from("s"),
        worktree: worktree.to_path_buf(),
    }
}

fn follow() -> Follow {
    protocol::fixtures::start_follow("f-1", "w-lisbon")
}

/// Being made, as the first answer has it.
fn lisbon() -> Workspace {
    let started_by = StartedBy::Session { session_id: "s".into(), call: None };
    Workspace { status: WorkspaceStatus::Creating, started_by, ..protocol::fixtures::workspace("w-lisbon") }
}

/// With the hub answering the one ask it's sent with `reply`, the call's text and whether it failed, as a chat in a
/// worktree with no files calls it.
async fn called(input: &Value, reply: Result<AskReply, ApiError>) -> (String, bool, WorkerAsk) {
    called_in(Path::new("worktree"), input, reply).await
}

/// As [`called`], from a chat in `worktree`.
pub(super) async fn called_in(
    worktree: &Path,
    input: &Value,
    reply: Result<AskReply, ApiError>,
) -> (String, bool, WorkerAsk) {
    let (frames, mut sent) = mpsc::channel(8);
    let asks = Asks::new(frames);
    let answering = async {
        let Some(WorkerFrame::Ask { id, ask, .. }) = sent.recv().await.map(|queued| queued.frame) else {
            panic!("the hub wasn't asked")
        };
        asks.answer(AskAnswer { answer: id, outcome: reply.into() });
        ask
    };
    let (asking, given) = (caller(worktree), params(input));
    let (called, asked) = tokio::join!(start(&asks, &asking, &given), answering);
    (called.text, called.is_error, asked)
}

#[test]
fn starting_a_workspace_is_described_in_the_owners_words_and_takes_a_prompt_with_what_it_may_choose() {
    let tool = definition();

    assert_eq!(tool["name"], START);
    assert_eq!(
        tool["description"],
        "Starts a workspace in this project, with its own branch and a chat whose agent gets your prompt once setup \
         is done. Write the prompt for an agent that knows nothing of this chat. Roundhouse tells you in this chat \
         when the prompt is taken, or why it wasn't. Each call starts another workspace. Use stop_following with the follow link to stop waiting."
    );
    let input = &tool["inputSchema"];
    assert_eq!(input["required"], json!(["prompt"]));
    let inputs: Vec<&str> = input["properties"].as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(inputs, ["prompt", "files", "repository", "agent", "model", "effort", "mode", "base"]);
    assert_eq!(
        (&input["properties"]["files"]["items"], &input["properties"]["files"]["maxItems"]),
        (&json!({ "type": "string" }), &json!(10))
    );
    assert_eq!(input["properties"]["agent"]["enum"], json!(["claude", "codex", "antigravity"]));
    assert_eq!(input["properties"]["mode"]["enum"], json!(["full_access", "plan"]));
    let described: Vec<&str> =
        inputs.iter().map(|name| input["properties"][name]["description"].as_str().unwrap()).collect();
    assert_eq!(
        described,
        [
            "What the new chat's agent is sent first.",
            "Files in your worktree that the prompt carries, by path.",
            "One of this project's repositories, by name, as get_project lists them. Needed only when it has more \
             than one.",
            "The agent the new chat runs.",
            "A model the agent offers in this project.",
            "An effort the model takes.",
            "The new chat's mode.",
            "The branch or commit to start from, if not the repository's default branch.",
        ]
    );
    let hints =
        json!({ "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false, "openWorldHint": false });
    assert_eq!(tool["annotations"], hints, "as proposing's");
}

#[test]
fn what_starting_takes_is_read_as_the_hub_is_asked_keyed_by_the_agents_call() {
    let named = json!({
        "arguments": { "prompt": "Fix it", "files": ["notes.md", "logs/parser.log"], "repository": "api",
            "agent": "codex", "model": "gpt-5.5", "effort": "high", "mode": "plan", "base": "origin/main" },
        "_meta": { "claudecode/toolUseId": "toolu_1" },
    });

    let (asked, paths) = arguments(named.as_object().unwrap()).unwrap();

    let expected = StartWorkspace {
        prompt: "Fix it".into(),
        attachments: Vec::new(),
        repository: Some("api".into()),
        agent: Some(AgentKind::Codex),
        model: Some(ModelName::named("gpt-5.5")),
        effort: Some(Effort::High),
        mode: Some(ModeChoice::Plan),
        base_ref: Some("origin/main".into()),
        call: Some("toolu_1".into()),
        key: "toolu_1".into(),
    };
    assert_eq!((asked, paths), (expected, vec!["notes.md".to_string(), "logs/parser.log".to_string()]));
    let unnamed = || arguments(&params(&json!({ "prompt": "Fix it" }))).unwrap().0;
    let (first, second) = (unnamed(), unnamed());
    assert_eq!((first.call, first.agent, first.base_ref), (None, None, None), "as Codex's CLI asks, choosing nothing");
    assert_ne!(first.key, second.key, "each call is its own ask");
    for wrong in [
        json!({}),
        json!({ "prompt": 1 }),
        json!({ "prompt": "Fix it", "agent": 2 }),
        json!({ "prompt": "Fix it", "brief": "x" }),
    ] {
        assert!(arguments(&params(&wrong)).is_err(), "{wrong}");
    }
    let refused = |files: Value| arguments(&params(&json!({ "prompt": "Fix it", "files": files }))).unwrap_err();
    assert_eq!(refused(json!("notes.md")), "files is a list of paths");
    assert_eq!(refused(json!(["notes.md", 1])), "files is a list of paths");
    assert_eq!(refused(json!(vec!["notes.md"; 11])), "a prompt can carry at most 10 files");
}

/// Asked again once its follow has ended, as after a hub restarted before it answered, it says how it ended, as the
/// news of the end did.
#[test]
fn a_start_asked_again_once_its_follow_ended_says_how_it_ended() {
    let ended = |how| Follow { ended: Some(FollowEnded { at_ms: 9, how }), ..follow() };
    let again = |how, workspace| started(&WorkspaceStarted { workspace, follow: ended(how) });

    let taken = again(FollowEnd::PromptTaken, Some(lisbon()));
    let not_made = again(FollowEnd::NotMade, None);
    let stopped = again(FollowEnd::CalledOffByPerson, Some(lisbon()));

    for (result, how) in [(taken, "prompt_taken"), (not_made, "not_made"), (stopped, "called_off_by_person")] {
        let body = result.structured.unwrap();
        assert_eq!(body["workspace"], "roundhouse://workspace/w-lisbon");
        assert_eq!(body["follow"], "roundhouse://follow/f-1");
        assert_eq!(body["ended"], true);
        assert_eq!(body["end_reason"], how);
    }
}

/// The hub's own words, after what didn't happen, and for a hub from before it could start one, which refuses the ask
/// as one it doesn't know, that it needs updating.
#[tokio::test]
async fn each_refusal_says_the_workspace_wasnt_started_and_why() {
    let input = json!({ "prompt": "Fix it" });
    let refusals = [
        (ErrorCode::InvalidRequest, "a prompt can't be empty", "a prompt can't be empty."),
        (
            ErrorCode::InvalidRequest,
            "this hub doesn't run antigravity. It runs claude and codex.",
            "this hub doesn't run antigravity. It runs claude and codex.",
        ),
        (
            ErrorCode::InvalidRequest,
            "this project has 3 repositories, so name one as repository: web, api or notes.",
            "this project has 3 repositories, so name one as repository: web, api or notes.",
        ),
        (ErrorCode::NotFound, "No such repository in this project.", "No such repository in this project."),
        (
            ErrorCode::Unsupported,
            "this hub, version 1, doesn't know that request",
            "this hub can't start workspaces until it's updated.",
        ),
    ];

    for (code, hub_said, said) in refusals {
        let (text, failed, asked) = called(&input, Err(ApiError::new(code, hub_said))).await;

        assert!(failed, "{hub_said}");
        let error: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(error["code"], "refused");
        assert_eq!(error["message"], format!("Roundhouse didn't start a workspace: {said}"));
        assert!(matches!(asked, WorkerAsk::StartWorkspace(_)));
    }
}

#[tokio::test]
async fn a_start_the_hub_doesnt_answer_within_its_time_says_not_to_start_it_again() {
    let (frames, _sent) = mpsc::channel(8);
    let asks = Asks::waiting_at_most(Duration::from_millis(10), frames);

    let called = start(&asks, &caller(Path::new("worktree")), &params(&json!({ "prompt": "Fix it" }))).await;

    assert!(called.is_error);
    let error: Value = serde_json::from_str(&called.text).unwrap();
    assert_eq!(error["code"], "start_unconfirmed");
    assert_eq!(
        error["message"],
        "Roundhouse didn't answer within a minute, so the workspace may have been started. Don't call start_workspace \
         again for this prompt, since each call starts another. Ask the person, who sees it in the sidebar."
    );
}

/// Its link and the follow of its start, and nothing of where it was made from or what its chat runs.
#[tokio::test]
async fn a_started_workspace_is_said_by_its_link_and_the_follow_of_its_start() {
    let answer = WorkspaceStarted { workspace: Some(lisbon()), follow: follow() };
    let choosing = json!({ "prompt": "Fix it", "repository": "api", "agent": "codex", "base": "origin/main" });

    let (text, failed, _) = called(&choosing, Ok(AskReply::WorkspaceStarted(answer))).await;

    assert!(!failed);
    assert_eq!(
        serde_json::from_str::<Value>(&text).unwrap(),
        json!({
            "workspace":"roundhouse://workspace/w-lisbon","follow":"roundhouse://follow/f-1","ended":false
        })
    );
}
