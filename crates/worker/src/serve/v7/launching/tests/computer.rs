use std::path::Path;

use protocol::worker::computer::Permission;
use protocol::worker::preparation::LaunchInputs;
use serde_json::Value;

use super::super::super::running::Hub;
use super::support::{KEEPS_WHAT_ITS_TOLD, end, inputs, launch, servers, stop, token, worker};
use super::tools::call_tool;
use crate::tools::stand_in_hub::{Answered, Asked};

/// The helpers' records among the agents', which last as long as each helper does.
fn helpers(room: &Path) -> Vec<String> {
    let agents = std::fs::read_dir(room.join("state/agents")).unwrap();
    let names = agents.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    names.filter(|name| name.starts_with("computer-")).collect()
}

/// Returns once its agent has been prompted. Until its launch is over, an agent can't use the computer.
async fn launched(hub: &Hub, worktree: &Path, run: u64) -> Value {
    launch(hub, LaunchInputs { computer: true, ..inputs(worktree) }, run).await;
    let servers = servers(worktree).await;
    let prompted = worktree.join("prompted");
    waiting::task::wait("the agent to be prompted", || prompted.exists()).await;
    for file in [worktree.join("given"), prompted] {
        std::fs::remove_file(file).unwrap();
    }
    servers
}

async fn open(port: u16, servers: &Value) -> String {
    call_tool(port, token(servers, "computer"), "/computer", "open_app", r#"{"app":"TextEdit"}"#).await
}

async fn allow(hub: &mut Hub, run: u64) {
    let call = hub.call().await;
    assert_eq!((call.chat.as_str(), call.run.get(), &call.asked), ("s", run, &Asked::Computer));
    call.answer(Answered::Computer(Permission::Allowed));
}

#[tokio::test]
async fn a_chats_first_call_starts_its_helper_and_restarting_its_agent_changes_only_the_computer_token() {
    let (running, mut hub, port) = worker(&format!("{KEEPS_WHAT_ITS_TOLD}\nprompted() {{ : > prompted; }}")).await;
    let (worktree, room) = (running.worktree(), running.room.path().to_owned());
    let old = launched(&hub, &worktree, 1).await;
    assert!(helpers(&room).is_empty(), "none until the chat first uses an app");
    let (answer, ()) = tokio::join!(open(port, &old), allow(&mut hub, 1));
    assert!(answer.starts_with("HTTP/1.1 200") && answer.contains("Opened TextEdit"), "{answer}");
    let while_running = helpers(&room);
    assert_eq!(while_running.len(), 1, "{while_running:?}");
    assert!(while_running[0].starts_with("computer-s-"), "{while_running:?}");

    end(&hub, 1).await;
    waiting::task::wait("the chat's helper to end", || helpers(&room).is_empty()).await;
    let new = launched(&hub, &worktree, 2).await;

    assert_eq!(old["roundhouse"], new["roundhouse"]);
    assert_ne!(token(&old, "computer"), token(&new, "computer"));
    assert!(open(port, &old).await.starts_with("HTTP/1.1 401"));
    let (opened, ()) = tokio::join!(open(port, &new), allow(&mut hub, 2));
    assert!(opened.contains("Opened TextEdit"), "{opened}");
    let current = helpers(&room);
    assert_eq!(current.len(), 1);
    assert_ne!(current, while_running);
    stop(running, &hub).await;
}
