//! What the hub keeps of an agent's start, refuses, and lets go of as it ends are the hub's own tests, in its
//! `hub/workspaces/starts`, and what the tool reads of a worktree the worker's, in its `tools/workspaces`.

#![cfg(test)]

use std::path::PathBuf;

use protocol::event::EventBody;
use protocol::prompt::Prompt;

use crate::attachments::png;
use crate::support::{
    TestDaemon, a_sleep_unique_to_this_run, assistant_text, calls, commit_settings, wait_for_pid, wait_for_setup,
    wait_for_turn_end, wait_until, workspace,
};

const START: &str = r#"mcp:start_workspace {"prompt":"attached","files":["shot.png","notes.txt"]}"#;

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
    assert_eq!(receipt["ended"], false);
    assert!(receipt["follow"].as_str().unwrap().starts_with("roundhouse://follow/"));
    wait_for_pid("the new workspace's setup to start", &sleep);
    drop(client);
    daemon.kill_hub();
    daemon.start_hub();

    let client = daemon.client();
    let started = client.workspace_list(false).unwrap().into_iter().find(|it| it.id != asking.id).unwrap();
    assert_eq!(receipt["workspace"], protocol::link::Link::Workspace(started.id.clone()).to_string());
    let mut chats = Vec::new();
    wait_until("its chat", || {
        chats = client.session_list(&started.id).unwrap();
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
    let folder = PathBuf::from(workspace(&client, &started.id).path.unwrap()).join(".context/attachments");
    assert_eq!(std::fs::read(folder.join("shot.png")).unwrap(), png(300));
    assert_eq!(std::fs::read(folder.join("notes.txt")).unwrap(), b"one\n");
}
