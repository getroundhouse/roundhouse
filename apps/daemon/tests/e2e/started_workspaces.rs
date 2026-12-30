//! What the hub keeps of an agent's start, refuses, and lets go of as it ends are the hub's own tests, in its
//! `hub/workspaces/starts`, and what the tool reads of a worktree the worker's, in its `tools/files`.

#![cfg(test)]

use std::path::PathBuf;

use protocol::event::EventBody;
use protocol::prompt::Prompt;

use crate::attachments::png;
use crate::support::{Gate, TestDaemon, assistant_text, calls, commit_settings, wait_until};

const START: &str = r#"mcp:start_workspace {"prompt":"attached","follow":true,"files":["shot.png","notes.txt"]}"#;

/// The prompt waits for the new workspace's setup, so a hub killed while the script runs leaves its files to the next.
#[test]
fn the_files_an_agent_starts_a_workspace_with_reach_its_chat_from_a_hub_killed_while_its_setup_ran() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (asking, chat) = daemon.workspace(&client);
    let worktree = PathBuf::from(asking.path.unwrap());
    std::fs::write(worktree.join("shot.png"), png(300)).unwrap();
    std::fs::write(worktree.join("notes.txt"), "one\n").unwrap();
    // Only the workspace the agent starts has a setup script.
    let (started, go) = (daemon.path("setup-started"), Gate::new(&daemon, "setup-go"));
    let setup = format!("touch {}; {}", started.display(), go.shell_wait());
    commit_settings(&daemon, &format!("[scripts]\nsetup = \"{setup}\"\n"));

    let answered = calls::run(&daemon, &client, &chat.id, START, 1);
    let [(said, false)] = answered.as_slice() else { panic!("one call that worked: {answered:?}") };
    let receipt: serde_json::Value = serde_json::from_str(said).unwrap();
    assert_eq!(receipt["follow_ended"], false);
    assert!(!receipt["follow_id"].as_str().unwrap().is_empty());
    wait_until("the new workspace's setup to start", || started.exists());
    drop(client);
    daemon.kill_hub();
    daemon.start_hub();

    let client = daemon.client();
    let started = test_hub::active_workspaces(&client).into_iter().find(|it| it.id != asking.id).unwrap();
    assert_eq!(receipt["workspace"], protocol::link::Link::Workspace(started.id.clone()).to_string());
    let mut chats = Vec::new();
    wait_until("its chat", || {
        chats = test_hub::listed_chats(&client, &started.id);
        !chats.is_empty()
    });
    go.open();
    let events = daemon.wait_for_turn_end(&client, &chats[0].id, 1);
    assert_eq!(
        assistant_text(&events),
        "attached: image/png 300 bytes | shot.png: on disk, 300 bytes | notes.txt: one"
    );
    let carried = events.iter().find_map(|event| match &event.body {
        EventBody::UserPrompt { prompt: Prompt { files, .. }, .. } => {
            Some(files.iter().map(|file| file.name.clone()).collect::<Vec<_>>())
        }
        _ => None,
    });
    assert_eq!(carried.unwrap(), ["shot.png", "notes.txt"]);
    check_follow(&daemon, &chat.id, &receipt["follow_id"]);
    let folder =
        PathBuf::from(test_hub::workspace_detail(&client, &started.id).path.unwrap()).join(".context/attachments");
    assert_eq!(std::fs::read(folder.join("shot.png")).unwrap(), png(300));
    assert_eq!(std::fs::read(folder.join("notes.txt")).unwrap(), b"one\n");
}

fn check_follow(daemon: &TestDaemon, chat: &protocol::model::ChatId, follow: &serde_json::Value) {
    let mut notices = Vec::new();
    wait_until("the agent to hear about startup and the first turn", || {
        notices = daemon
            .events(chat)
            .iter()
            .filter_map(|event| {
                let EventBody::UserPrompt { from, .. } = &event.body else { return None };
                protocol::worker::reads::follow_prompt(from)
            })
            .collect();
        notices.len() >= 2
    });
    assert_eq!(notices[0]["follow_id"], *follow);
    assert_eq!(notices[0]["happened"], "prompt_taken");
    assert_eq!(notices[0]["follow_ended"], true);
    assert_eq!(notices[1]["happened"], "turn_ended");
    assert_eq!(notices[1]["follow_id"], notices[0]["chat_follow_id"]);
    assert_ne!(notices[1]["follow_id"], *follow);
    assert_eq!(notices[1]["follow_ended"], false);
}

/// Through the worker's MCP server and a second worker, including the model list read for the target.
#[test]
fn claude_starts_a_codex_chat_in_an_existing_workspace() {
    use protocol::client::chats::ChatsClient;
    use protocol::client::related_records::Target;
    use protocol::link::Link;
    use protocol::model::{AgentKind, ModelName};
    use serde_json::json;

    let program = env!("CARGO_BIN_FILE_NATIVE_STANDIN_native_standin").to_owned();
    let mut daemon = TestDaemon::prepared_with(vec![(agents::ENV_CODEX_BIN, program)]);
    daemon.env.set("NATIVE_STANDIN_DIR", daemon.repo().to_string_lossy().as_ref());
    daemon.start_hub();
    let model = ModelName::named("reviewer");
    crate::model_discovery::offer_models(&daemon, &model);
    let client = daemon.client();
    let (source, caller) = daemon.workspace(&client);
    let target = test_hub::create_workspace(&client, &source.project_id).unwrap();
    let initial =
        client.send(|api: ChatsClient| api.ensure_open(target.id.clone(), AgentKind::Claude)).wait().unwrap().unwrap();
    client.send(|api: ChatsClient| api.close(initial, false)).wait().unwrap().unwrap();
    let args = json!({
        "selection_id":"codex/reviewer/deliberate/standard",
        "workspace": Link::Workspace(target.id.clone()).to_string(),
        "prompt":"Review the parser",
    });
    let answered = calls::run(&daemon, &client, &caller.id, &format!("mcp:start_chat {args}"), 1);
    let [(said, false)] = answered.as_slice() else { panic!("one call that worked: {answered:?}") };
    let receipt: serde_json::Value = serde_json::from_str(said).unwrap();
    let chats = test_hub::listed_chats(&client, &target.id);
    let [started] = chats.as_slice() else { panic!("expected one chat") };
    assert_eq!(receipt, json!({"chat":Link::Chat(started.id.clone()).to_string(),"following":false}));
    assert_eq!(started.agent, AgentKind::Codex);
    let starts = crate::support::related_records(&client, &caller.id).starts;
    assert!(starts.iter().any(|start| start.target == Target::Chat(started.id.clone())));
    crate::model_discovery::saw_first_turn(&target, &model);
}
