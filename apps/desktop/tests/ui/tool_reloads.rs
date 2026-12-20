#![cfg(test)]

use desktop::workspace_pane::WorkspacePane;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, TestAppContext};
use protocol::capability::setup::{ConnectsAgain, ListsTools, ServerState, ServerTool, ToolServerState};
use protocol::client::{ApiError, ClientRequest, ErrorCode};
use protocol::fixtures::{observed, tool_server, tool_server_needing_sign_in};
use protocol::model::{AgentKind, RunCapabilities, RunId, SessionId, SessionStatus};
use test_hub::{Asked, TestHub, ToolServerScript};

use crate::support::{Ui, open_on_the_chat};
use crate::tool_servers::{chat, named, open_card, plug_says, said};

/// More than there are stops for Tab in a chat's window before its plug.
const MOST_TABS: usize = 60;

fn with_notion() -> (TestHub, SessionId) {
    let (hub, chat) = chat();
    hub.tool_servers().add(&named("Notion", tool_server("notion")));
    let description =
        agents::descriptions().into_iter().find(|description| description.kind == AgentKind::Claude).unwrap();
    hub.update_session(&chat, |session| {
        session.agent = AgentKind::Claude;
        session.agent_capabilities = Some(RunCapabilities::new(RunId::new(1), description.capabilities));
    });
    (hub, chat)
}

fn with_servers() -> (TestHub, SessionId) {
    let (hub, chat) = with_notion();
    hub.tool_servers().add(&named("Runbooks", tool_server("runbooks")));
    let notion = ToolServerState { tools: Some(14), ..said("Notion", Some("notion"), ServerState::Connected) };
    let runbooks = ToolServerState {
        error: Some("Connection refused".into()),
        ..said("Runbooks", Some("runbooks"), ServerState::Failed)
    };
    let docs = said("docs-search", None, ServerState::NeedsSignIn);
    hub.observe(observed::tool_servers(chat.clone(), vec![notion, runbooks, docs]));
    (hub, chat)
}

fn open<'a>(cx: &'a mut TestAppContext, hub: &TestHub, chat: &SessionId) -> Ui<'a> {
    let mut ui = open_on_the_chat(cx, hub, chat);
    ui.wait("the plug", |ui| plug_says(ui, "MCP servers"));
    ui
}

/// The hub’s server list can put the plug and its card on screen before the agent’s report reaches the chat.
fn open_card_showing(ui: &mut Ui<'_>, row: &str) {
    open_card(ui);
    ui.wait(row, |ui| ui.shows_label("mcp-card", row));
}

fn notion(tool: &str) -> ToolServerState {
    ToolServerState {
        catalog: ServerTool::catalog(&[serde_json::json!({"name":tool,"description":"Search the docs."})]),
        tools: Some(1),
        ..said("Notion", Some("notion"), ServerState::Connected)
    }
}

#[gpui_kit::test]
fn a_saved_edit_keeps_the_tools_available_and_a_pending_connection_has_an_arrow(cx: &mut TestAppContext) {
    let (hub, chat) = with_servers();
    let waits = |server| ToolServerState { connects_again: Some(ConnectsAgain::WhenItsTurnEnds), ..server };
    let servers = vec![waits(notion("find")), waits(said("Runbooks", Some("runbooks"), ServerState::Failed))];
    let asked: Asked = hub.asked();
    let mut ui = open(cx, &hub, &chat);
    open_card_showing(&mut ui, "Notion, 14 tools");

    hub.observe(observed::tool_servers(chat, servers));
    ui.wait("the saved edit", |ui| ui.shows_label("mcp-card", "Notion, Updates after this turn"));
    assert!(ui.shows_label("mcp-card", "Runbooks, Connects after this turn"));
    assert!(ui.visible("mcp-reload-Runbooks") && ui.shows_label("mcp-card", "Connect Runbooks now"));
    ui.hover("mcp-hubs-0");
    assert!(!ui.has("mcp-reload-Notion"), "the list has the only Reload for this server");
    ui.click("mcp-hubs-0");
    assert!(ui.shows_label("mcp-card", "find, Search the docs."));
    ui.click("mcp-reload-Notion");
    ui.wait("the hub to be asked", |_| asked.count("session_reload_tool_server") == 1);
    assert_eq!(asked.last("session_reload_tool_server").unwrap()["server"], "Notion");
}

#[gpui_kit::test]
fn reload_keeps_the_tool_list_open_until_claude_lists_the_new_tools(cx: &mut TestAppContext) {
    let (hub, chat) = with_notion();
    let show = |server| hub.observe(observed::tool_servers(chat.clone(), vec![server]));
    show(notion("old"));
    let asked: Asked = hub.asked();
    let mut ui = open(cx, &hub, &chat);
    ui.bring_to_front();
    open_card_showing(&mut ui, "Notion, 1 tool");
    ui.click("mcp-hubs-0");
    ui.press("tab");
    assert!(focused(&mut ui, "mcp-tool-0"));
    ui.press("tab");
    assert!(focused(&mut ui, "mcp-reload-Notion"));
    ui.press("enter");
    ui.wait("the hub to be asked", |_| asked.count("session_reload_tool_server") == 1);

    show(said("Notion", Some("notion"), ServerState::Starting));
    ui.wait("the old list to go", |ui| ui.has("mcp-reloading"));
    ui.hover("new-tab");
    ui.wait_out_a_tooltip();
    assert!(focused(&mut ui, "mcp-back"));
    assert!(!ui.has("mcp-tools") && !ui.has("mcp-reload-Notion"));
    show(ToolServerState {
        lists_tools: Some(ListsTools::NextTurn),
        ..said("Notion", Some("notion"), ServerState::Connected)
    });
    ui.wait("when the tools will be known", |ui| ui.has("mcp-next-turn"));
    assert!(!ui.has("mcp-reloading") && ui.visible("mcp-back"));
    assert!(ui.bounds("mcp-next-turn").size.height > ui.bounds("mcp-back").size.height, "the explanation wraps");
    show(notion("new"));
    ui.wait("the new tools", |ui| ui.shows_label("mcp-card", "new, Search the docs."));
    assert!(ui.visible("mcp-reload-Notion") && !ui.has("mcp-next-turn"));
    ui.press("enter");
    assert!(ui.has("mcp-listed"));
}

#[gpui_kit::test]
fn the_open_list_uses_the_report_for_timing_and_the_description_for_the_agents_name(cx: &mut TestAppContext) {
    let mut agents = agents::descriptions();
    let agent = agents.iter_mut().find(|agent| agent.kind == AgentKind::Codex).unwrap();
    agent.name = "Atlas".to_string();
    let run = RunCapabilities::new(RunId::new(1), agent.capabilities.clone());
    let hub = TestHub::builder().agents(agents).build();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let chat = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    hub.update_session(&chat, |session| {
        session.agent = AgentKind::Codex;
        session.agent_capabilities = Some(run);
    });
    hub.tool_servers().add(&named("Notion", tool_server("notion")));
    let show = |server| hub.observe(observed::tool_servers(chat.clone(), vec![server]));
    show(notion("find"));
    let mut ui = open(cx, &hub, &chat);
    ui.bring_to_front();
    open_card_showing(&mut ui, "Notion, 1 tool");
    ui.click("mcp-hubs-0");
    assert!(ui.has("mcp-tools"), "{:?}", ui.labels_in("mcp-card"));

    let connected = said("Notion", Some("notion"), ServerState::Connected);
    show(ToolServerState { lists_tools: Some(ListsTools::NextTurn), ..connected.clone() });
    ui.wait("the notice about the next turn", |ui| ui.has("mcp-next-turn"));
    assert!(
        ui.shows_label("mcp-card", "Atlas will list the tools at the start of its next turn."),
        "{:?}",
        ui.labels_in("mcp-card")
    );

    show(connected);
    ui.wait("the report no longer promises a list", |ui| ui.has("mcp-listed") && !ui.has("mcp-next-turn"));
}

#[gpui_kit::test]
fn a_failed_reload_leaves_the_reason_and_a_way_to_try_again(cx: &mut TestAppContext) {
    let (hub, chat) = with_notion();
    let show = |server| hub.observe(observed::tool_servers(chat.clone(), vec![server]));
    show(notion("find"));
    let mut ui = open(cx, &hub, &chat);
    open_card_showing(&mut ui, "Notion, 1 tool");
    ui.click("mcp-hubs-0");
    ui.click("mcp-reload-Notion");
    show(said("Notion", Some("notion"), ServerState::Starting));
    ui.wait("reloading", |ui| ui.has("mcp-reloading"));
    ui.click("mcp-back");
    assert!(ui.shows_label("mcp-card", "Notion, Connecting…") && !ui.has("mcp-reload-Notion"));
    show(ToolServerState { error: Some("Refused".into()), ..said("Notion", Some("notion"), ServerState::Failed) });
    ui.wait("the failure", |ui| ui.shows_label("mcp-card", "Notion, Couldn’t connect, Refused"));
    assert!(ui.visible("mcp-reload-Notion") && ui.shows_label("mcp-card", "Connect Notion now"));
}

/// An observation is forgotten as its run ends, so it's the hub's record of what the run claims that's left.
#[gpui_kit::test]
fn a_chat_whose_agent_isnt_running_has_none(cx: &mut TestAppContext) {
    let (hub, chat) = with_servers();
    hub.clear_observations();
    let mut ui = open(cx, &hub, &chat);

    open_card(&mut ui);

    assert!(ui.shows_label("mcp-card", "Notion") && ui.shown("mcp-reload-").is_empty());
}

#[gpui_kit::test]
fn a_press_asks_the_hub_to_have_the_agent_connect_to_that_server_again(cx: &mut TestAppContext) {
    let (hub, chat) = with_servers();
    let asked: Asked = hub.asked();
    let mut ui = open(cx, &hub, &chat);
    open_card_showing(&mut ui, "Notion, 14 tools");
    for server in ["Runbooks, Couldn’t connect, Connection refused", "docs-search, Sign in from its CLI"] {
        assert!(ui.shows_label("mcp-card", server), "{server}");
    }
    assert!(ui.shows_label("mcp-card", "Reload Notion") && ui.shows_label("mcp-card", "Connect Runbooks now"));

    ui.hover("new-tab");
    assert!(ui.has("mcp-card"), "the pointer can be on its way to a button");
    ui.hover("mcp-reload-Runbooks");
    ui.wait_out_a_tooltip();
    ui.click("mcp-reload-Runbooks");

    ui.wait("the hub to be asked", |_| asked.count("session_reload_tool_server") == 1);
    let reload = asked.last("session_reload_tool_server").unwrap();
    assert_eq!(reload["server"], "Runbooks");
    assert!(!ui.visible("mcp-reload-Notion"), "until its row is pointed at");
    ui.hover("mcp-hubs-0");
    ui.click("mcp-reload-Notion");
    ui.wait("the other too", |_| asked.count("session_reload_tool_server") == 2);
    assert!(plug_says(&mut ui, "MCP servers"), "as quiet as before");
}

#[gpui_kit::test]
fn what_the_hub_refuses_is_said_as_the_panes_other_refusals_are(cx: &mut TestAppContext) {
    let (hub, chat) = with_servers();
    hub.wire().refuse(
        |request| matches!(request, ClientRequest::SessionReloadToolServer(_)),
        ApiError::new(ErrorCode::Conflict, "the chat's agent isn't running"),
    );
    let mut ui = open(cx, &hub, &chat);
    open_card_showing(&mut ui, "Notion, 14 tools");

    ui.click("mcp-reload-Runbooks");

    let refused = "Couldn't reload it: the chat's agent isn't running";
    ui.wait("why", |ui| ui.view().error.as_deref() == Some(refused));
    assert!(ui.visible("mcp-card") && ui.on("mcp-reload-Runbooks"), "it can be pressed again");
    assert!(ui.shows_label("mcp-card", "Runbooks, Couldn’t connect, Connection refused"), "the row says nothing of it");
}

#[gpui_kit::test]
fn a_hub_that_doesnt_know_it_is_asked_once_and_then_no_row_has_it_until_the_next_connection(cx: &mut TestAppContext) {
    let (hub, chat) = with_servers();
    hub.wire().refuse(
        |request| matches!(request, ClientRequest::SessionReloadToolServer(_)),
        ApiError::new(ErrorCode::Unsupported, "unknown request"),
    );
    let mut ui = open(cx, &hub, &chat);
    open_card_showing(&mut ui, "Notion, 14 tools");

    ui.click("mcp-reload-Runbooks");

    ui.wait("none", |ui| ui.shown("mcp-reload-").is_empty());
    let why = "Couldn't reload it: this hub can't do that until it's updated";
    assert_eq!(ui.view().error.as_deref(), Some(why));
    crate::catching_up::connect_again(&mut ui);
    ui.wait("each, on the next connection, which can be another build's", |ui| ui.shown("mcp-reload-").len() == 3);
}

#[gpui_kit::test]
fn every_one_is_off_while_the_hub_is_away(cx: &mut TestAppContext) {
    let (hub, chat) = with_servers();
    let mut ui = open(cx, &hub, &chat);
    open_card_showing(&mut ui, "Notion, 14 tools");
    assert!(ui.on("mcp-reload-Notion") && ui.on("mcp-reload-Runbooks"));

    let pane = ui.pane().unwrap();
    ui.cx.update(|cx| pane.update(cx, WorkspacePane::hub_went_away));

    assert!(ui.off("mcp-reload-Notion") && ui.off("mcp-reload-Runbooks"));
}

#[gpui_kit::test]
fn a_press_on_the_plug_or_its_card_leaves_the_focus_in_the_composer(cx: &mut TestAppContext) {
    let (hub, chat) = with_servers();
    let mut ui = open(cx, &hub, &chat);
    ui.press("a");
    open_card_showing(&mut ui, "Notion, 14 tools");

    ui.click("mcp");
    ui.press("b");
    ui.click("mcp-hubs-0");
    ui.press("c");

    assert_eq!(ui.composer_text(), "abc");
}

fn focused(ui: &mut Ui<'_>, id: &'static str) -> bool {
    ui.frame();
    ui.cx.update_window(ui.handle, |_, window, _| window.try_find(id).and_then(|e| e.focused())).unwrap() == Some(true)
}

fn tab_to_card(ui: &mut Ui<'_>) {
    ui.bring_to_front();
    let tabs = (1..=MOST_TABS).find(|_| {
        ui.press("tab");
        ui.has("mcp-card")
    });
    assert!(tabs.is_some(), "no stop of Tab's showed the card");
}

#[gpui_kit::test]
fn sign_in_and_cancel_keep_the_same_keyboard_stop_while_the_page_can_be_reopened(cx: &mut TestAppContext) {
    let (hub, chat) = chat();
    let serving = TestHub::start_tool_server(ToolServerScript::default());
    let mut server = named("Linear", tool_server_needing_sign_in("linear"));
    server.url = serving.server();
    hub.tool_servers().add_to(&server, &hub.projects()[0].id);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the plug", |ui| ui.has("mcp"));
    tab_to_card(&mut ui);
    ui.press("tab");
    assert!(focused(&mut ui, "mcp-sign-in-linear"));

    ui.press("enter");

    ui.wait("the browser page", |ui| ui.has("mcp-reopen"));
    assert!(focused(&mut ui, "mcp-end-sign-in"));
    ui.press("shift-tab");
    assert!(focused(&mut ui, "mcp-reopen"));
    ui.press("tab");
    ui.press("enter");
    assert!(focused(&mut ui, "mcp-sign-in-linear"));
}

#[gpui_kit::test]
fn the_keyboard_reaches_every_button_of_the_card_through_the_plug(cx: &mut TestAppContext) {
    let (hub, chat) = with_servers();
    let asked: Asked = hub.asked();
    let mut ui = open(cx, &hub, &chat);
    tab_to_card(&mut ui);
    ui.wait("the agent's servers", |ui| ui.has("mcp-reload-docs-search"));
    for button in ["mcp-reload-Notion", "mcp-reload-Runbooks", "mcp-reload-docs-search"] {
        ui.press("tab");
        assert!(focused(&mut ui, button) && ui.visible(button), "{button}");
    }
    ui.press("shift-tab");
    ui.press("shift-tab");
    assert!(focused(&mut ui, "mcp-reload-Notion"));
    ui.wait_out_a_tooltip();
    assert!(ui.has("mcp-card"), "for as long as the focus is in it");

    ui.press("enter");
    ui.wait("the hub to be asked", |_| asked.count("session_reload_tool_server") == 1);
    assert!(focused(&mut ui, "mcp-reload-Notion"), "it keeps the focus");
    ui.press("shift-tab");
    assert!(ui.has("mcp-card"), "the plug");
    ui.press("shift-tab");

    ui.wait_out_a_tooltip();
    assert!(!ui.has("mcp-card"), "what's before the plug");
    ui.press("tab");
    assert!(ui.has("mcp-card"), "the plug again");
    for _ in 0..3 {
        ui.press("tab");
    }
    assert!(focused(&mut ui, "mcp-reload-docs-search"));
    ui.press("tab");
    ui.wait_out_a_tooltip();
    assert!(!ui.has("mcp-card"), "what's after the plug");
}
