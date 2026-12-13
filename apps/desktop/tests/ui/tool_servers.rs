#![cfg(test)]

use desktop::workspace_pane::WorkspacePane;
use gpui_kit::{AppContext as _, ElementId, ScrollDelta, TestAppContext, point, px};
use protocol::capability::setup::{ServerState, ToolServerState};
use protocol::client::tool_sign_ins::{ToolSignInBegun, ToolSignInReturned, ToolSignInTo, redirect};
use protocol::event::{EventBody, TaskKind, TaskTool};
use protocol::fixtures::{observed, tool_server, tool_server_needing_sign_in, tool_server_wanting_more_access};
use protocol::model::{SessionId, SessionStatus, ToolServer, ToolServerId, ToolServerName};
use test_hub::events::{first_turn, replied, task, text, user_prompt};
use test_hub::{
    Asked, TestHub, ToolServerAsks, ToolServerPage, ToolServerPerson, ToolServerRefreshing, ToolServerScript,
    ToolServerStandIn,
};

use crate::settings::open_settings;
use crate::support::{SentBack, Ui, one_chat, open_on_the_chat, redirect_of, sidebar_row, with_a_chat};

pub(crate) fn plug_says(ui: &mut Ui<'_>, said: &str) -> bool {
    ui.labelled(said).iter().any(|plug| plug.path().last().is_some_and(|id| *id == "mcp".into()))
}

fn called(ui: &Ui<'_>, server: &str) -> String {
    let transcript = ui.transcript().unwrap();
    ui.cx.read_entity(&transcript, |transcript, _| transcript.server_shown(&server.into()))
}

#[gpui_kit::test]
fn the_card_follows_the_hubs_servers_and_what_the_agent_says_of_them(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    assert!(!ui.has("mcp"), "a chat with no servers has no plug");
    let project = hub.projects()[0].id.clone();

    let t1 = named("Linear (Northwind)", tool_server("t-1"));
    hub.tool_servers().add(&t1);
    hub.tool_servers().set_for_project(&project, std::slice::from_ref(&t1.id));
    ui.wait("the plug", |ui| plug_says(ui, "MCP servers"));
    ui.hover("mcp");
    ui.wait_out_a_tooltip();
    assert!(ui.shows_label("mcp-card", "Linear (Northwind)"), "nobody has said anything of it");

    let failed = said("Linear_Northwind", Some("t-1"), ServerState::Failed);
    hub.observe(observed::tool_servers(chat, vec![failed]));
    ui.hover("mcp");
    ui.wait_out_a_tooltip();
    ui.wait("what the agent says", |ui| ui.shows_label("mcp-card", "Linear (Northwind), Couldn’t connect"));
    assert_eq!(called(&ui, "Linear_Northwind"), "Linear (Northwind)");

    let t2 = named("Docs", tool_server("t-2"));
    let t1_renamed = named("Linear", t1);
    hub.tool_servers().add(&t2);
    hub.tool_servers().add(&t1_renamed);
    hub.tool_servers().set_for_project(&project, &[t1_renamed.id.clone(), t2.id.clone()]);

    ui.wait("the server added", |ui| ui.shows_label("mcp-card", "Docs, Connects when idle"));
    ui.wait("the server renamed", |ui| ui.shows_label("mcp-card", "Linear, Couldn’t connect"));
    ui.wait("the chat's calls to it", |ui| called(ui, "Linear_Northwind") == "Linear");
    assert_eq!(called(&ui, "Linear"), "Linear", "as agents are given it from now on");
}

pub(crate) fn named(name: &str, server: ToolServer) -> ToolServer {
    ToolServer { name: ToolServerName::stored(name.into()), ..server }
}

pub(crate) fn said(name: &str, hubs: Option<&str>, state: ServerState) -> ToolServerState {
    ToolServerState { hubs: hubs.map(Into::into), ..ToolServerState::new(name.into(), state) }
}

#[gpui_kit::test]
fn the_line_of_a_background_task_of_an_mcp_servers_tool_has_the_persons_name_for_the_server(cx: &mut TestAppContext) {
    let mut export = task(TaskKind::Command, "toolu-1", "Linear_Northwind/export_issues");
    export.tool = Some(TaskTool { server: "Linear_Northwind".into(), tool: "export_issues".into() });
    let listed = EventBody::AgentTasks { tasks: vec![export], stopped: Vec::new() };
    let said = [listed, text("msg-1", "hello"), replied("hello", 2, 0.01)];
    let (hub, chat) = one_chat(SessionStatus::Background, first_turn(user_prompt("say:hello"), said));
    hub.tool_servers().add(&named("Linear (Northwind)", tool_server("t-1")));

    let mut ui = open_on_the_chat(cx, &hub, &chat);

    ui.wait("the task's line", |ui| !ui.labelled("Linear (Northwind): Export issues").is_empty());
}

pub(crate) fn chat() -> (TestHub, SessionId) {
    let events = first_turn(user_prompt("say:hello"), [text("msg-1", "hello"), replied("hello", 2, 0.01)]);
    one_chat(SessionStatus::Idle, events)
}

#[gpui_kit::test]
fn the_plugs_card_shows_once_the_pointer_rests_and_the_plug_says_whats_to_be_signed_in_to(cx: &mut TestAppContext) {
    let (hub, chat) = chat();
    hub.tool_servers().add(&named("Linear", tool_server_needing_sign_in("t-1")));
    hub.tool_servers().add(&named("Notion", tool_server("t-2")));
    let notion = ToolServerState { tools: Some(14), ..said("Notion", Some("t-2"), ServerState::Connected) };
    let failed =
        ToolServerState { error: Some("Connection refused".into()), ..said("docs", None, ServerState::Failed) };
    let sign_in = said("tickets", None, ServerState::NeedsSignIn);
    hub.observe(observed::tool_servers(chat.clone(), vec![notion, failed, sign_in]));
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the plug", |ui| plug_says(ui, "MCP servers, Linear needs you to sign in"));

    ui.hover("mcp");
    assert!(!ui.has("mcp-card"), "passing over the plug shows nothing");
    ui.wait_out_a_tooltip();
    assert!(ui.visible("mcp-card"), "resting on it does");

    for server in [
        "Linear, Needs you to sign in",
        "Sign in to Linear",
        "Notion, 14 tools",
        "docs, Couldn’t connect, Connection refused",
        "tickets, Sign in from its CLI",
    ] {
        assert!(ui.shows_label("mcp-card", server), "{server}");
    }
    let offered = ui.shown("mcp-sign-in-");
    assert_eq!(
        offered,
        [ElementId::from("mcp-sign-in-t-1")],
        "only one of the hub's servers is signed in to from here"
    );
    ui.hover("new-tab");
    ui.wait_out_a_tooltip();
    ui.wait("the card to go", |ui| !ui.has("mcp-card"));
}

pub(crate) fn open_card(ui: &mut Ui<'_>) {
    ui.hover("mcp");
    ui.wait_out_a_tooltip();
    assert!(ui.visible("mcp-card"));
}

fn page_opened(ui: &mut Ui<'_>, before: Option<&str>) -> String {
    ui.wait("the server's page", |ui| ui.cx.opened_url().as_deref() != before);
    ui.cx.opened_url().unwrap()
}

fn sent_back_to(stand_in: &ToolServerStandIn, page: &str) -> SentBack {
    SentBack { to: redirect_of(page), query: stand_in.visit(&ToolServerPage::new(page)) }
}

fn signed_in_elsewhere(hub: &TestHub, stand_in: &ToolServerStandIn) -> ToolServerId {
    let (client, id) = (hub.connect("elsewhere").unwrap(), client_core::new_tool_sign_in_id());
    let to = ToolSignInTo::New { id: "t".into(), name: "Linear".into(), url: stand_in.server().as_str().to_string() };
    let begun = client.tool_sign_in_start(&id, to, redirect(17867)).unwrap();
    let ToolSignInBegun::Page { page } = begun else { panic!("{begun:?}") };
    let returned = stand_in.visit(&ToolServerPage::new(page.as_str()));
    client.tool_sign_in_finish(&id, ToolSignInReturned::new(returned)).unwrap().id
}

#[gpui_kit::test]
fn a_sign_in_from_the_card_is_every_chats_and_can_be_tried_again_until_the_hub_says_it_works(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let first = with_a_chat(&hub, &project, "first");
    let second = with_a_chat(&hub, &project, "second");
    let serving = TestHub::start_tool_server(ToolServerScript { lasts: Some(60), ..ToolServerScript::default() });
    let linear = signed_in_elsewhere(&hub, &serving);
    serving.change(|script| script.refreshing = ToolServerRefreshing::Refused("invalid_grant"));
    hub.tool_servers().check_sign_ins();
    let button = || ElementId::from(format!("mcp-sign-in-{linear}"));
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the workspaces", |ui| ui.has(sidebar_row(&first)) && ui.has(sidebar_row(&second)));
    ui.click(sidebar_row(&first));
    ui.wait("the plug to say so", |ui| plug_says(ui, "MCP servers, Linear needs you to sign in"));
    serving.change(|script| {
        (script.refreshing, script.person) = (ToolServerRefreshing::Works, ToolServerPerson::Refuses);
    });
    open_card(&mut ui);

    ui.click(button());

    let page = page_opened(&mut ui, None);
    ui.wait("the row to say so", |ui| ui.shows_label("mcp-card", "Linear, Signing in"));
    assert!(!ui.has(button()), "the row offers to manage the current sign-in");
    assert!(plug_says(&mut ui, "MCP servers, Linear needs you to sign in"), "as the hub's record does");
    ui.click(sidebar_row(&second));
    ui.wait("the other workspace", |ui| {
        ui.view().selected() == Some(&second) && plug_says(ui, "MCP servers, Linear needs you to sign in")
    });
    open_card(&mut ui);
    assert!(ui.shows_label("mcp-card", "Linear, Signing in"), "in another workspace's chat");
    assert!(ui.shows_label("mcp-card", "Open sign-in page for Linear again"));
    assert!(ui.shows_label("mcp-card", "Cancel sign-in to Linear"));
    let asked = hub.asked();
    let starts = asked.count("tool_sign_in_start");
    ui.cx.update(|cx| cx.open_url(""));
    ui.click("mcp-reopen");
    assert_eq!(ui.cx.opened_url().as_deref(), Some(page.as_str()));
    assert_eq!(asked.count("tool_sign_in_start"), starts);

    ui.click("mcp-end-sign-in");
    assert!(ui.on(button()) && !ui.has("mcp-reopen") && !ui.has("mcp-end-sign-in"));
    ui.wait("the hub to cancel the sign-in", |_| asked.count("tool_sign_in_cancel") == 1);
    ui.click(button());
    let page = page_opened(&mut ui, Some(&page));
    sent_back_to(&serving, &page).follow();
    let why = "Linear, Needs you to sign in, Couldn't sign in: the sign-in was refused";
    ui.wait("why it came to nothing", |ui| ui.shows_label("mcp-card", why));
    serving.change(|script| script.person = ToolServerPerson::Approves);
    ui.click(button());
    let again = page_opened(&mut ui, Some(&page));
    assert!(ui.shows_label("mcp-card", "Linear, Signing in"));
    sent_back_to(&serving, &again).follow();
    ui.wait("the plug to be quiet", |ui| plug_says(ui, "MCP servers"));
    ui.wait("the card to follow", |ui| ui.shows_label("mcp-card", "Linear"));
    assert!(!ui.has(button()));
}

fn two_to_sign_in_to(script: ToolServerScript) -> (TestHub, ToolServerStandIn, SessionId) {
    let serving = TestHub::start_tool_server(script);
    let (hub, chat) = chat();
    for name in ["Linear", "Notion"] {
        let mut server = named(name, tool_server_needing_sign_in(&name.to_lowercase()));
        server.url = serving.server();
        hub.tool_servers().add(&server);
    }
    (hub, serving, chat)
}

#[gpui_kit::test]
fn the_button_signs_in_to_its_own_server_and_starting_another_takes_its_place(cx: &mut TestAppContext) {
    let (hub, serving, chat) = two_to_sign_in_to(ToolServerScript::default());
    let asked: Asked = hub.asked();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the plug", |ui| plug_says(ui, "MCP servers, Linear, Notion need you to sign in"));
    open_card(&mut ui);

    ui.click("mcp-sign-in-notion");

    let opened = page_opened(&mut ui, None);
    assert!(opened.starts_with(&format!("{}/authorize?", serving.issuer())), "{opened}");
    assert!(ui.shows_label("mcp-card", "Notion, Signing in"));
    assert!(ui.on("mcp-sign-in-linear") && ui.shows_label("mcp-card", "Linear, Needs you to sign in"));
    ui.click("mcp-sign-in-linear");
    ui.wait("the other", |ui| ui.shows_label("mcp-card", "Linear, Signing in"));
    assert!(ui.on("mcp-sign-in-notion") && ui.shows_label("mcp-card", "Notion, Needs you to sign in"));
    // It's asked on a separate thread, so the hub may not have it yet as the card says it's signing in.
    crate::support::wait_until("the hub to be asked to start the second", || asked.count("tool_sign_in_start") >= 2);
    assert_eq!(asked.count("tool_sign_in_start"), 2);
}

#[gpui_kit::test]
fn the_button_is_off_while_the_hub_is_away_and_says_why_where_theres_no_way_to_sign_in(cx: &mut TestAppContext) {
    let script = ToolServerScript { asks: ToolServerAsks::Nothing, ..ToolServerScript::default() };
    let (hub, _serving, chat) = two_to_sign_in_to(script);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the plug", |ui| plug_says(ui, "MCP servers, Linear, Notion need you to sign in"));
    open_card(&mut ui);
    ui.click("mcp-sign-in-notion");
    let why = "Notion, Needs you to sign in, This server has no sign-in. Anyone who can reach it can use it.";
    ui.wait("why there's no way", |ui| ui.shows_label("mcp-card", why));
    assert!(ui.on("mcp-sign-in-notion") && ui.on("mcp-sign-in-linear"));

    let pane = ui.pane().unwrap();
    ui.cx.update(|cx| pane.update(cx, WorkspacePane::hub_went_away));

    assert!(ui.off("mcp-sign-in-notion") && ui.off("mcp-sign-in-linear"));
}

#[gpui_kit::test]
fn a_server_that_wants_more_access_is_signed_in_to_again_from_the_card_or_from_settings(cx: &mut TestAppContext) {
    let serving = TestHub::start_tool_server(ToolServerScript::default());
    let (hub, chat) = chat();
    let mut linear = named("Linear", tool_server_wanting_more_access("linear"));
    linear.url = serving.server();
    hub.tool_servers().add(&linear);
    let asked: Asked = hub.asked();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the plug", |ui| plug_says(ui, "MCP servers, Linear wants more access"));
    open_card(&mut ui);
    assert!(ui.shows_label("mcp-card", "Linear, Needs you to sign in again, Wants more access"));

    ui.click("mcp-sign-in-linear");

    page_opened(&mut ui, None);
    assert!(ui.shows_label("mcp-card", "Linear, Signing in"));
    open_settings(&mut ui);
    ui.click("settings-page-mcp");
    assert!(ui.shows_label("mcp-server-linear", "Sign in for more access"));
    ui.wait("the sign-in from the card", |ui| ui.has("mcp-cancel"));
    ui.click("mcp-cancel");
    ui.click("mcp-more-linear");
    ui.click_menu_item("Sign in again");
    ui.wait("another", |ui| ui.has("mcp-open-page"));
    assert_eq!(asked.count("tool_sign_in_start"), 2);
}

#[gpui_kit::test]
fn a_card_of_more_servers_than_fit_stays_in_the_window_and_scrolls_to_the_last(cx: &mut TestAppContext) {
    let (hub, chat) = chat();
    for n in 0..40 {
        hub.tool_servers().add(&named(&format!("Server {n:02}"), tool_server_needing_sign_in(&format!("t-{n:02}"))));
    }
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the plug", |ui| ui.has("mcp"));

    open_card(&mut ui);

    let window = ui.cx.update_window(ui.handle, |_, window, _| window.viewport_size()).unwrap();
    let card = ui.bounds("mcp-card");
    assert!(card.top() >= px(0.0) && card.bottom() <= window.height, "{card:?} in {window:?}");
    assert!(ui.visible("mcp-sign-in-t-00") && !ui.visible("mcp-sign-in-t-39"));
    ui.scroll("mcp-listed", ScrollDelta::Pixels(point(px(0.0), px(-10_000.0))));
    assert!(ui.visible("mcp-sign-in-t-39") && !ui.visible("mcp-sign-in-t-00"));
}

fn inspectable() -> ToolServerState {
    let mut server = said("browser", None, ServerState::Connected);
    server.tools = Some(2);
    server.built_in = Some(protocol::capability::setup::BuiltInServer::Browser);
    server.catalog = protocol::capability::setup::ServerTool::catalog(&[
        serde_json::json!({"name":"snapshot"}),
        serde_json::json!({"name":"click","description":"Click an element.\nThis is more detail."}),
    ]);
    server
}

#[gpui_kit::test]
fn inspecting_a_tool_keeps_the_card_open_and_back_returns_to_the_same_row(cx: &mut TestAppContext) {
    let (hub, chat) = chat();
    let mut counted = said("notes", None, ServerState::Connected);
    counted.tools = Some(2);
    hub.observe(observed::tool_servers(chat.clone(), vec![inspectable(), counted]));
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the plug", |ui| ui.has("mcp"));
    open_card(&mut ui);
    ui.click("mcp-own-0");
    assert!(ui.has("mcp-listed"), "a count alone has no list");
    ui.click("mcp-built-in-0");
    assert!(ui.shows_label("mcp-card", "click, Click an element."));
    assert!(!ui.has("mcp-tool-1"), "a name alone has no detail button");
    ui.click("mcp-tool-0");
    ui.hover("new-tab");
    ui.wait_out_a_tooltip();
    assert!(ui.has("mcp-about") && ui.shows_label("mcp-card", "Back to browser"));
    ui.click("mcp-back");
    assert!(ui.has("mcp-tools"));
    ui.press("enter");
    assert!(ui.has("mcp-about"), "Enter reopens the same tool");
    ui.click("mcp-back");
    ui.click("mcp-back");
    assert!(ui.has("mcp-listed"));
    ui.press("enter");
    assert!(ui.has("mcp-tools"), "Enter reopens the same server");
    ui.press("escape");
    ui.wait("dismissed", |ui| !ui.has("mcp-card"));
    open_card(&mut ui);
    assert!(ui.has("mcp-listed"), "another opening starts at the server list");
}

#[gpui_kit::test]
fn when_the_agent_stops_offering_a_tool_the_card_leaves_its_details(cx: &mut TestAppContext) {
    let (hub, chat) = chat();
    hub.observe(observed::tool_servers(chat.clone(), vec![inspectable()]));
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the plug", |ui| ui.has("mcp"));
    open_card(&mut ui);
    ui.click("mcp-built-in-0");
    ui.click("mcp-tool-0");
    assert!(ui.has("mcp-about"));
    let mut changed = inspectable();
    changed.catalog = changed.catalog[1..].into();
    changed.tools = Some(1);
    hub.observe(observed::tool_servers(chat.clone(), vec![changed]));
    ui.wait("the remaining tools", |ui| ui.has("mcp-tools") && !ui.has("mcp-about"));
    hub.observe(observed::tool_servers(chat, vec![said("browser", None, ServerState::Disabled)]));
    ui.wait("the new list of servers", |ui| ui.has("mcp-listed"));
}

#[gpui_kit::test]
fn tab_reaches_tools_below_the_fold_and_back_keeps_the_list_scrolled(cx: &mut TestAppContext) {
    let (hub, chat) = chat();
    let mut server = inspectable();
    server.tools = Some(16);
    server.catalog = protocol::capability::setup::ServerTool::collect((0..16).map(|i| {
        protocol::capability::setup::ServerTool::definition(
            &format!("tool_{i:02}"),
            &serde_json::json!({"description":"Query the service."}),
        )
    }));
    hub.observe(observed::tool_servers(chat.clone(), vec![server]));
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.bring_to_front();
    ui.wait("the plug", |ui| ui.has("mcp"));
    open_card(&mut ui);
    ui.click("mcp-built-in-0");
    assert!(!ui.visible("mcp-tool-15"));
    for _ in 0..16 {
        ui.press("tab");
    }
    assert!(ui.visible("mcp-tool-15"));
    ui.press("enter");
    assert!(ui.has("mcp-about"));
    ui.click("mcp-back");
    assert!(ui.visible("mcp-tool-15"));
    assert!(!ui.visible("mcp-tool-0"));
}
