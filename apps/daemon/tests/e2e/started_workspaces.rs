//! What the hub keeps of an agent's start, refuses, and lets go of as it ends are the hub's own tests, in its
//! `hub/workspaces/starts`, and what the tool reads of a worktree the worker's, in its `tools/files`.

#![cfg(test)]

use std::path::PathBuf;

use protocol::event::EventBody;
use protocol::prompt::Prompt;

use crate::attachments::png;
use crate::support::{
    TestDaemon, a_sleep_unique_to_this_run, assistant_text, calls, commit_settings, read_all, wait_for_pid,
    wait_for_setup, wait_for_turn_end, wait_until, workspace,
};

const START: &str = r#"mcp:start_workspace {"prompt":"attached","follow":true,"files":["shot.png","notes.txt"]}"#;

/// The prompt waits for the new workspace's setup, so a hub killed while the script runs leaves its files to the next.
#[test]
fn the_files_an_agent_starts_a_workspace_with_reach_its_chat_from_a_hub_killed_while_its_setup_ran() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (sleep, long) = (a_sleep_unique_to_this_run(), daemon.path("long-setup"));
    commit_settings(&daemon, &format!("[scripts]\nsetup = \"test -f {} && exec {sleep}; true\"\n", long.display()));
    let (asking, chat) = daemon.workspace(&client);
    let worktree = PathBuf::from(asking.path.unwrap());
    std::fs::write(worktree.join("shot.png"), png(300)).unwrap();
    std::fs::write(worktree.join("notes.txt"), "one\n").unwrap();
    wait_for_setup(&client, &asking.id);
    std::fs::write(&long, "").unwrap();

    let answered = calls::run(&client, &chat.id, START, 1);
    let [(said, false)] = answered.as_slice() else { panic!("one call that worked: {answered:?}") };
    let receipt: serde_json::Value = serde_json::from_str(said).unwrap();
    assert_eq!(receipt["follow_ended"], false);
    assert!(!receipt["follow_id"].as_str().unwrap().is_empty());
    wait_for_pid("the new workspace's setup to start", &sleep);
    drop(client);
    daemon.kill_hub();
    daemon.start_hub();

    let client = daemon.client();
    let started = test_hub::active_workspaces(&client).into_iter().find(|it| it.id != asking.id).unwrap();
    assert_eq!(receipt["workspace"], protocol::link::Link::Workspace(started.id.clone()).to_string());
    let mut chats = Vec::new();
    wait_until("its chat", || {
        chats = test_hub::listed_sessions(&client, &started.id);
        !chats.is_empty()
    });
    let events = wait_for_turn_end(&client, &chats[0].id, 1);
    // After the words saying another chat's agent sent it, which the fake agent names as nothing.
    let given = assistant_text(&events);
    assert!(given.ends_with(" | image/png 300 bytes | shot.png: on disk, 300 bytes | notes.txt: one"), "{given}");
    let carried = events.iter().find_map(|event| match &event.body {
        EventBody::UserPrompt { prompt: Prompt { files, .. }, .. } => {
            Some(files.iter().map(|file| file.name.clone()).collect::<Vec<_>>())
        }
        _ => None,
    });
    assert_eq!(carried.unwrap(), ["shot.png", "notes.txt"]);
    let mut notices = Vec::new();
    wait_until("the agent to hear about startup and the first turn", || {
        notices = read_all(&client, &chat.id)
            .iter()
            .filter_map(|event| {
                let EventBody::UserPrompt { from, .. } = &event.body else { return None };
                protocol::worker::reads::follow_prompt(from)
            })
            .collect();
        notices.len() >= 2
    });
    assert_eq!(notices[0]["follow_id"], receipt["follow_id"]);
    assert_eq!(notices[0]["happened"], "prompt_taken");
    assert_eq!(notices[0]["follow_ended"], true);
    assert_eq!(notices[1]["happened"], "turn_ended");
    assert_eq!(notices[1]["follow_id"], notices[0]["chat_follow_id"]);
    assert_ne!(notices[1]["follow_id"], receipt["follow_id"]);
    assert_eq!(notices[1]["follow_ended"], false);
    let folder = PathBuf::from(workspace(&client, &started.id).path.unwrap()).join(".context/attachments");
    assert_eq!(std::fs::read(folder.join("shot.png")).unwrap(), png(300));
    assert_eq!(std::fs::read(folder.join("notes.txt")).unwrap(), b"one\n");
}

/// Through the worker's MCP server and a second worker, including the model list read for the target.
#[test]
fn claude_starts_a_codex_chat_in_an_existing_workspace() {
    use protocol::link::Link;
    use protocol::model::{AgentKind, ModelName, StartedBy};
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
    let initial = client.session_ensure(&target.id, AgentKind::Claude).unwrap();
    client.session_close(&initial.id).unwrap();
    let args = json!({
        "selection_id":"codex/reviewer/deliberate/standard",
        "workspace": Link::Workspace(target.id.clone()).to_string(),
        "prompt":"Review the parser",
    });
    let answered = calls::run(&client, &caller.id, &format!("mcp:start_chat {args}"), 1);
    let [(said, false)] = answered.as_slice() else { panic!("one call that worked: {answered:?}") };
    let receipt: serde_json::Value = serde_json::from_str(said).unwrap();
    let chats = test_hub::listed_sessions(&client, &target.id);
    let [started] = chats.as_slice() else { panic!("expected one chat") };
    assert_eq!(receipt, json!({"chat":Link::Session(started.id.clone()).to_string(),"following":false}));
    assert_eq!(started.agent, AgentKind::Codex);
    assert!(matches!(&started.started_by, StartedBy::Session{session_id,call:Some(_)} if *session_id == caller.id));
    crate::model_discovery::saw_first_turn(&target, &model);
}
