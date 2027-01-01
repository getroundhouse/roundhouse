#![cfg(test)]

use gpui_kit::{SharedString, TestAppContext};
use protocol::capability::setup::{ServerState, ToolServerState};
use protocol::fixtures::{observed, tool_server};
use protocol::model::{AgentKind, ChatId, RunCapabilities, RunId};
use test_hub::{Asked, TestHub, Turn};

use crate::support::{Ui, open_on_the_chat};
use crate::tool_servers::{named, open_card, plug_says, said};

const RESTART: &str = "ChatControls.restart";

fn running(agent: AgentKind, status: Turn) -> (TestHub, ChatId) {
    let hub = TestHub::builder().adapters_with_static_claude(agents::offers()).build();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let chat = hub.chat(&workspace, status, Vec::new());
    let description = agents::descriptions().into_iter().find(|description| description.kind == agent).unwrap();
    hub.set_agent(&chat, |chat| {
        chat.selection.agent = agent;
        chat.capabilities = Some(RunCapabilities::new(RunId::new(4), description.capabilities));
    });
    (hub, chat)
}

fn restart_from_the_menu(ui: &mut Ui<'_>, chat: &ChatId) {
    ui.right_click(SharedString::from(format!("chat-{chat}")));
    ui.click_menu_item("Restart agent");
}

/// Whether the last restart asked for was forced, and of which run.
fn last(asked: &Asked) -> (RunId, bool) {
    let (_, run, force): (ChatId, RunId, bool) = asked.last_input(RESTART).unwrap();
    (run, force)
}

#[gpui_kit::test]
fn restarting_a_working_chats_agent_asks_first_and_then_stops_its_turn(cx: &mut TestAppContext) {
    let (hub, chat) = running(AgentKind::Claude, Turn::Working);
    let asked = hub.asked();
    let mut ui = open_on_the_chat(cx, &hub, &chat);

    restart_from_the_menu(&mut ui, &chat);

    let lead = "It's working, and restarting stops its turn. The conversation picks up where it was.";
    ui.wait("the question", |ui| ui.asked() == Some(("Restart the agent?".into(), lead.into())));
    assert_eq!(last(&asked), (RunId::new(4), false), "the hub decides whether to ask");
    ui.click("restart-agent-keep");
    assert!(ui.asked().is_none());
    assert_eq!(asked.count(RESTART), 1, "keeping it working sends nothing");

    restart_from_the_menu(&mut ui, &chat);
    ui.wait("the question again", |ui| ui.asked().is_some());
    ui.click("restart-agent-act");

    ui.wait("the restart", |_| asked.count(RESTART) == 3);
    hub.complete_stop(&chat);
    assert_eq!(last(&asked), (RunId::new(4), true));
    ui.wait("nothing more asked", |ui| ui.asked().is_none());
}

#[gpui_kit::test]
fn an_idle_chats_agent_restarts_without_asking_and_one_that_isnt_running_has_no_restart(cx: &mut TestAppContext) {
    let (hub, idle) = running(AgentKind::Claude, Turn::Idle);
    let asked = hub.asked();
    let workspace = hub.workspaces()[0].id.clone();
    let gone = hub.chat(&workspace, Turn::Idle, Vec::new());
    let mut ui = open_on_the_chat(cx, &hub, &idle);

    restart_from_the_menu(&mut ui, &idle);

    ui.wait("the restart", |_| asked.count(RESTART) == 1);
    hub.complete_stop(&idle);
    assert_eq!(last(&asked), (RunId::new(4), false));
    ui.frame();
    assert!(ui.asked().is_none(), "nothing to stop, so nothing to ask");
    ui.right_click(SharedString::from(format!("chat-{gone}")));
    assert!(!ui.labelled("Rename…").is_empty() && ui.labelled("Restart agent").is_empty());
}

#[gpui_kit::test]
fn connecting_a_new_server_asks_before_restarting_a_working_codex_agent(cx: &mut TestAppContext) {
    let (hub, chat) = running(AgentKind::Codex, Turn::Working);
    let asked = hub.asked();
    hub.tool_servers().add(&named("Linear", tool_server("linear")));
    hub.tool_servers().add(&named("Brilliant", tool_server("brilliant")));
    let linear = ToolServerState { tools: Some(14), ..said("Linear", Some("linear"), ServerState::Connected) };
    hub.observe(observed::tool_servers(chat.clone(), vec![linear]));
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the plug", |ui| plug_says(ui, "MCP servers"));
    open_card(&mut ui);

    let row = "Brilliant, Connects when idle";
    ui.wait("the Brilliant row", |ui| ui.shows_label("mcp-card", row));
    assert!(ui.shows_label("mcp-card", "Connect Brilliant now"));
    assert!(ui.visible("mcp-reload-Brilliant"), "with no row pointed at");
    ui.click("mcp-reload-Brilliant");

    let lead = "Reloading Brilliant restarts the agent, which stops its turn. The conversation picks up where it was.";
    ui.wait("the question", |ui| ui.asked() == Some(("Restart the agent?".into(), lead.into())));
    ui.hover("restart-agent-keep");
    ui.wait_out_a_tooltip();
    assert!(!ui.visible("mcp-card"), "the card goes under the question");
    ui.click("restart-agent-act");
    ui.wait("the restart", |_| asked.count(RESTART) == 2);
    hub.complete_stop(&chat);
    assert_eq!(last(&asked), (RunId::new(4), true));
}
