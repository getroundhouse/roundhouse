use protocol::capability::approvals::ModeChoice;
use protocol::model::{Follow, FollowEnd, FollowEnded, StartedBy, Workspace, WorkspaceStatus};
use protocol::worker::{StartWorkspace, WorkspaceStarted};
use serde_json::{Map, Value, json};

use super::calls::{START, definition};
use super::said::{refused, started};
use crate::hub::agents::StartModel;

fn params(arguments: &Value) -> Map<String, Value> {
    json!({ "arguments": arguments }).as_object().unwrap().clone()
}

fn follow() -> Follow {
    protocol::fixtures::start_follow("f-1", "w-lisbon")
}

/// Being made, as the first answer has it.
fn lisbon() -> Workspace {
    let started_by = StartedBy::Session { session_id: "s".into(), call: None };
    Workspace { status: WorkspaceStatus::Creating, started_by, ..protocol::fixtures::workspace("w-lisbon") }
}

#[test]
fn starting_a_workspace_is_described_in_the_owners_words_and_takes_a_prompt_with_what_it_may_choose() {
    let tool = definition();

    assert_eq!(tool["name"], START);
    assert_eq!(
        tool["description"],
        "Starts a workspace on this hub, with its own branch and a chat whose agent gets your prompt once setup \
         is done. Write the prompt for an agent that knows nothing of this chat. Roundhouse tells you in this chat \
         when the prompt is taken, or why it wasn't. Each call starts another workspace. Use stop_following with follow_id to stop waiting."
    );
    let input = &tool["inputSchema"];
    assert_eq!(input["required"], json!(["prompt"]));
    let inputs: Vec<&str> = input["properties"].as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(
        inputs,
        [
            "prompt",
            "files",
            "follow",
            "repository",
            "model_scale_level",
            "speed",
            "selection_id",
            "mode",
            "project",
            "base",
            "provider"
        ]
    );
    assert_eq!(
        (&input["properties"]["files"]["items"], &input["properties"]["files"]["maxItems"]),
        (&json!({ "type": "string" }), &json!(10))
    );
    assert_eq!(input["properties"]["model_scale_level"]["minimum"], 1);
    assert_eq!(input["properties"]["mode"]["enum"], json!(["full_access", "plan"]));
    let described: Vec<&str> =
        inputs.iter().map(|name| input["properties"][name]["description"].as_str().unwrap()).collect();
    assert_eq!(
        described,
        [
            "What the new chat's agent is sent first.",
            "Files in your worktree that the prompt carries, by path.",
            "Also follow the new chat before it receives the prompt. This call returns the startup follow_id. Startup news gives the separate chat_follow_id once the chat exists. Stopping one leaves the other alone.",
            "Repository name from list_projects. Needed only when the selected project has more than one.",
            "Pass a requested level directly. Roundhouse uses the first available choice at that level on the person's model scale. Omit both model_scale_level and selection_id to use the starting level for new workspaces.",
            "Preferred speed ID for a level, including the default level. Falls back to an available speed. Omit for the person's usual speed.",
            "Copy a matching ID from get_model_catalog or get_model_scale for the destination. It specifies the agent, model, effort and speed. Omit model_scale_level and speed.",
            "The new chat's mode.",
            "Use a project link from list_projects. Defaults to this workspace’s project.",
            "The branch or commit to start from, if not the repository's default branch.",
            "Where the workspace runs, such as local for the hub's own computer, if not the project's provider. An unknown name is refused with the ones the project can use.",
        ]
    );
    let hints =
        json!({ "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false, "openWorldHint": false });
    assert_eq!(tool["annotations"], hints, "as proposing's");
}

#[test]
fn a_start_uses_the_agents_call_id_or_the_post_key_when_the_cli_omits_it() {
    let key = "post".into();
    let arguments = |params: &Map<String, Value>| super::calls::arguments(params, &key);
    let named = json!({
        "arguments": { "prompt": "Fix it", "files": ["notes.md", "logs/parser.log"], "project": "roundhouse://project/p-1", "repository": "api",
            "model_scale_level": 3, "speed": "fast", "mode": "plan", "base": "origin/main", "provider": "local" },
        "_meta": { "claudecode/toolUseId": "toolu_1" },
    });

    let (asked, model, paths) = arguments(named.as_object().unwrap()).unwrap();

    let expected = StartWorkspace {
        follow_chat: false,
        prompt: "Fix it".into(),
        attachments: Vec::new(),
        project_id: Some("p-1".into()),
        repository: Some("api".into()),
        agent: None,
        model: None,
        effort: None,
        mode: Some(ModeChoice::Plan),
        base_ref: Some("origin/main".into()),
        provider: Some("local".into()),
        call: Some("toolu_1".into()),
        key: "toolu_1".into(),
    };
    assert_eq!((asked, paths), (expected, vec!["notes.md".to_string(), "logs/parser.log".to_string()]));
    assert_eq!(
        model,
        StartModel::Scale { level_number: Some(3), speed: Some(protocol::capability::settings::Speed::Fast) }
    );
    let (unnamed, default, _) = arguments(&params(&json!({ "prompt": "Fix it" }))).unwrap();
    assert_eq!((unnamed.call, unnamed.agent, unnamed.base_ref, unnamed.provider), (None, None, None, None));
    assert_eq!(unnamed.key, key);
    assert_eq!(default, StartModel::Scale { level_number: None, speed: None });
    for wrong in [
        json!({}),
        json!({ "prompt": 1 }),
        json!({ "prompt": "Fix it", "project": "p-1" }),
        json!({ "prompt": "Fix it", "project_id": "p-1" }),
        json!({ "prompt": "Fix it", "project": "roundhouse://workspace/p-1" }),
        json!({ "prompt": "Fix it", "project": null }),
        json!({ "prompt": "Fix it", "project": 1 }),
        json!({ "prompt": "Fix it", "agent": 2 }),
        json!({ "prompt": "Fix it", "provider": 3 }),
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
        assert_eq!(body["follow_id"], "f-1");
        assert_eq!(body["follow_ended"], true);
        assert_eq!(body["end_reason"], how);
    }
}

#[test]
fn refusals_say_the_workspace_wasnt_started_and_why() {
    for why in ["a prompt can't be empty", "No such repository in this project."] {
        let answer = refused("refused", why);
        assert!(answer.is_error);
        let error: Value = serde_json::from_str(&answer.text).unwrap();
        assert_eq!(error["code"], "refused");
        assert_eq!(error["message"], format!("Roundhouse didn't start a workspace: {}.", why.trim_end_matches('.')));
    }
}

#[test]
fn a_started_workspace_is_said_by_its_link_and_the_follow_of_its_start() {
    let answer = started(&WorkspaceStarted { workspace: Some(lisbon()), follow: follow() });
    assert!(!answer.is_error);
    assert_eq!(
        serde_json::from_str::<Value>(&answer.text).unwrap(),
        json!({
            "workspace":"roundhouse://workspace/w-lisbon","follow_id":"f-1","follow_ended":false
        })
    );
}
