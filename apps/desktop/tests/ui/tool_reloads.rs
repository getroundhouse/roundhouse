#![cfg(test)]

use desktop::workspace_pane::WorkspacePane;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, TestAppContext};
use protocol::capability::setup::{ConnectsAgain, ServerState, ToolServerState};
use protocol::client::{ApiError, ClientRequest, ErrorCode};
use protocol::fixtures::{observed, tool_server};
use protocol::model::{AgentKind, RunCapabilities, RunId, SessionId};
use test_hub::{Asked, TestHub};

use crate::support::{Ui, open_on_the_chat};
use crate::tool_servers::{chat, named, open_card, plug_says, said};

/// More than there are stops for Tab in a chat's window before its plug.
const MOST_TABS: usize = 60;

fn with_servers() -> (TestHub, SessionId) {
    let (hub, chat) = chat();
    for name in ["Notion", "Runbooks"] {
        hub.tool_servers().add(&named(name, tool_server(&name.to_lowercase())));
    }
    let notion = ToolServerState { tools: Some(14), ..said("Notion", Some("notion"), ServerState::Connected) };
    let runbooks = ToolServerState {
        error: Some("Connection refused".into()),
        ..said("Runbooks", Some("runbooks"), ServerState::Failed)
    };
    let docs = said("docs-search", None, ServerState::NeedsSignIn);
    hub.observe(observed::tool_servers(chat.clone(), vec![notion, runbooks, docs]));
    let description =
        agents::descriptions().into_iter().find(|description| description.kind == AgentKind::Claude).unwrap();
    hub.update_session(&chat, |session| {
        session.agent = AgentKind::Claude;
        session.agent_capabilities = Some(RunCapabilities::new(RunId::new(1), description.capabilities));
    });
    (hub, chat)
}

fn open<'a>(cx: &'a mut TestAppContext, hub: &TestHub, chat: &SessionId) -> Ui<'a> {
    let mut ui = open_on_the_chat(cx, hub, chat);
    ui.wait("the plug", |ui| plug_says(ui, "MCP servers"));
    ui
}

#[gpui_kit::test]
fn one_to_be_connected_to_once_the_turn_ends_says_so_under_its_reload(cx: &mut TestAppContext) {
    let (hub, chat) = with_servers();
    let waits = |name: &str, state| ToolServerState {
        error: Some("Connection refused".into()),
        connects_again: Some(ConnectsAgain::WhenItsTurnEnds),
        ..said(name, Some(&name.to_lowercase()), state)
    };
    let servers = vec![waits("Notion", ServerState::Connected), waits("Runbooks", ServerState::Failed)];
    hub.observe(observed::tool_servers(chat.clone(), servers));
    let asked: Asked = hub.asked();
    let mut ui = open(cx, &hub, &chat);

    open_card(&mut ui);

    for server in ["Notion", "Runbooks"] {
        assert!(ui.shows_label("mcp-card", &format!("{server}, When its turn ends")), "{server}");
    }
    assert!(ui.visible("mcp-reload-Notion") && ui.visible("mcp-reload-Runbooks"), "with no row pointed at");
    ui.click("mcp-reload-Notion");
    ui.wait("the hub to be asked", |_| asked.count("session_reload_tool_server") == 1);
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
    open_card(&mut ui);
    for server in
        ["Notion, 14 tools", "Runbooks, Can't be reached, Connection refused", "docs-search, Sign in from its CLI"]
    {
        assert!(ui.shows_label("mcp-card", server), "{server}");
    }
    assert!(ui.shows_label("mcp-card", "Reload Notion") && ui.shows_label("mcp-card", "Reload Runbooks"));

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
    open_card(&mut ui);

    ui.click("mcp-reload-Runbooks");

    let refused = "Couldn't reload it: the chat's agent isn't running";
    ui.wait("why", |ui| ui.view().error.as_deref() == Some(refused));
    assert!(ui.visible("mcp-card") && ui.on("mcp-reload-Runbooks"), "it can be pressed again");
    assert!(ui.shows_label("mcp-card", "Runbooks, Can't be reached, Connection refused"), "the row says nothing of it");
}

#[gpui_kit::test]
fn a_hub_that_doesnt_know_it_is_asked_once_and_then_no_row_has_it_until_the_next_connection(cx: &mut TestAppContext) {
    let (hub, chat) = with_servers();
    hub.wire().refuse(
        |request| matches!(request, ClientRequest::SessionReloadToolServer(_)),
        ApiError::new(ErrorCode::Unsupported, "unknown request"),
    );
    let mut ui = open(cx, &hub, &chat);
    open_card(&mut ui);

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
    open_card(&mut ui);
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
    open_card(&mut ui);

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

#[gpui_kit::test]
fn the_keyboard_reaches_every_button_of_the_card_through_the_plug(cx: &mut TestAppContext) {
    let (hub, chat) = with_servers();
    let asked: Asked = hub.asked();
    let mut ui = open(cx, &hub, &chat);
    ui.bring_to_front();
    let tabs = (1..=MOST_TABS).find(|_| {
        ui.press("tab");
        ui.has("mcp-card")
    });
    assert!(tabs.is_some(), "no stop of Tab's showed the card");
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
