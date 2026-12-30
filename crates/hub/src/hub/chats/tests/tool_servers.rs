use std::sync::Arc;

use protocol::capability::setup::{ConnectsAgain, ServerState, ToolServerState};
use protocol::capability::{Claimed, Control, Report};
use protocol::client::chat_controls::ChatControlsClient;
use protocol::client::chats::ChatRefusal;
use protocol::client::tool_servers::ToolServerEdit;
use protocol::event::TurnOutcome;
use protocol::fixtures::turn_ended;
use protocol::model::ChatId;
use protocol::prompt::Prompt;
use test_worker::ExecutionCommand;

use crate::hub::stand_in_workers::{
    Asked, a_chat, hub_with_stand_in_workers, sends, the_agent_reports, the_agent_says,
};
use crate::hub::tests::{claimed, tool_servers_of};
use crate::hub::{ChatKey, ChatToolServers, Hub};
use crate::store::Chat;
use crate::tool_servers::tests::{edit, signed_in};

fn linear(state: ServerState) -> ToolServerState {
    ToolServerState { hubs: Some("t".into()), ..ToolServerState::new("Linear".into(), state) }
}

/// What the chat's agent was asked to connect to again.
fn reloads(asked: &Asked, chat: &Chat) -> Vec<Control> {
    let commands = asked.worker(&chat.workspace_id).commanded().into_iter();
    let controls = commands.filter_map(|(to, command)| {
        let ExecutionCommand::Control(request) = command else { return None };
        (to == chat.id).then_some(request.control).flatten().map(|control| *control)
    });
    controls.filter(|control| matches!(control, Control::Reload { .. } | Control::Reconnect { .. })).collect()
}

async fn is(hub: &Arc<Hub>, asked: &Asked, chat: &ChatId, state: ServerState) {
    the_agent_reports(hub, asked, chat, Report::ToolServers { servers: vec![linear(state)] }).await;
}

#[tokio::test]
async fn a_changed_server_is_reloaded_as_the_turn_ends_and_the_person_can_reload_it_while_the_agent_runs() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let mut claims = claimed();
    claims.setup.tool_servers = Some(Claimed {});
    claims.setup.tool_server_reconnect = Some(Claimed {});
    claims.setup.tool_server_reload = Some(Claimed {});
    asked.agents.set_capabilities(claims);
    signed_in(tool_servers_of(&hub), "t", "Linear");
    let (_, chat) = a_chat(&hub).await;
    let reload = Control::Reload { server: "Linear".into() };

    let controls = ChatControlsClient::new(hub.seven_for_test("test", tokio::runtime::Handle::current()));
    let not_running = controls.reload_tool_server(chat.id.clone(), "Linear".into()).await.unwrap().unwrap_err();
    assert!(matches!(not_running, ChatRefusal::Conflict(_)));
    assert!(asked.launches(&chat.id).is_empty(), "no agent is started for it");

    sends(&hub, &chat.id, Prompt::new("go")).await;
    the_agent_says(&hub, &asked, &chat.id, []).await;
    is(&hub, &asked, &chat.id, ServerState::Connected).await;
    let url = Some("https://mcp.example.com/mcp?tools=some".into());
    tool_servers_of(&hub).edit(ToolServerEdit { url, ..edit("t") }).unwrap();
    let key = ChatKey { workspace_id: chat.workspace_id.clone(), chat_id: chat.id.clone() };
    let waits = || {
        let said = hub.observation_value::<ChatToolServers>(&key).unwrap_or_default();
        said.iter().any(|server| server.connects_again == Some(ConnectsAgain::WhenItsTurnEnds))
    };
    waiting::task::wait("clients to be told it waits for the turn to end", waits).await;
    assert_eq!(reloads(&asked, &chat), []);

    the_agent_says(&hub, &asked, &chat.id, [turn_ended(TurnOutcome::Success)]).await;
    waiting::task::wait("the agent to be asked", || reloads(&asked, &chat).len() == 1).await;
    waiting::task::wait("nothing to wait any more", || !waits()).await;

    controls.reload_tool_server(chat.id.clone(), "Linear".into()).await.unwrap().unwrap();
    assert_eq!(reloads(&asked, &chat), [reload.clone(), reload]);
    let unknown = controls.reload_tool_server(chat.id.clone(), "Notion".into()).await.unwrap().unwrap_err();
    assert!(matches!(unknown, ChatRefusal::Missing(_)));
    is(&hub, &asked, &chat.id, ServerState::Disabled).await;
    let off = controls.reload_tool_server(chat.id.clone(), "Linear".into()).await.unwrap().unwrap_err();
    assert!(matches!(off, ChatRefusal::Conflict(_)));
}
