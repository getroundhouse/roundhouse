#![cfg(test)]

use gpui_kit::{ScrollDelta, TestAppContext, point, px};
use protocol::client::{ApiError, ClientRequest, ErrorCode};
use protocol::fixtures::tool_server;
use protocol::model::{ToolServer, ToolServerUrl};
use test_hub::{TestHub, ToolServerAsks, ToolServerScript};

use super::open_settings;
use super::tool_server_check::buttons;
use super::tool_server_edit::edit;
use super::tool_servers::{KEY, KEY_WAY, choose, fill_in, type_in};
use super::tool_sign_in::refused;
use crate::support::Ui;

/// Opens Add server in Settings, filled in with a key.
pub(super) fn filled_in_on(cx: &mut TestAppContext, hub: TestHub) -> (TestHub, Ui<'_>) {
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.click("settings-page-project-repo-1");
    ui.click("settings-page-mcp");
    ui.wait("Add server to be on", |ui| ui.on("mcp-add"));
    fill_in(&mut ui, "Runbooks", "https://mcp.example.com/mcp");
    choose(&mut ui, KEY_WAY);
    ui.paste_text(KEY);
    (hub, ui)
}

/// Refused as any request the hub doesn't know is, which client-core's `refusals` words.
#[gpui_kit::test]
fn a_hub_from_before_saves_is_to_be_updated_to_add_a_server(cx: &mut TestAppContext) {
    let hub = super::tool_sign_in::project_hub();
    hub.wire().refuse(
        |r| matches!(r, ClientRequest::ToolServerSave(_)),
        ApiError::new(ErrorCode::Unsupported, "a hub from before saves"),
    );
    let asked = hub.asked();
    let (_hub, mut ui) = filled_in_on(cx, hub);

    ui.click("mcp-panel-go");

    assert_eq!(refused(&mut ui), "Couldn't add it: this hub can't do that until it's updated");
    assert_eq!(buttons(&mut ui), ("Add server".to_string(), None));
    let asked_each = ["tool_server_save", "tool_server_check", "tool_server_add"].map(|method| asked.count(method));
    assert_eq!(asked_each, [1, 0, 0]);
}

/// The hub hears of it, so that running agents are asked to connect to it again.
#[gpui_kit::test]
fn an_edit_thats_saved_anyway_says_so_to_the_hub(cx: &mut TestAppContext) {
    let serving = TestHub::start_tool_server(ToolServerScript {
        asks: ToolServerAsks::Answers(401),
        ..ToolServerScript::default()
    });
    let hub = super::tool_sign_in::project_hub();
    let runbooks =
        ToolServer { url: ToolServerUrl::stored(serving.server().as_str().to_string()), ..tool_server("runbooks") };
    hub.tool_servers().add(&runbooks);
    let asked = hub.asked();
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.click("settings-page-project-repo-1");
    ui.click("settings-page-mcp");
    ui.wait("its row", |ui| ui.has("mcp-more-runbooks"));

    edit(&mut ui, &"runbooks".into());
    type_in(&mut ui, "mcp-key", KEY);
    ui.click("mcp-panel-go");
    let name = runbooks.name;
    assert_eq!(refused(&mut ui), format!("{name} refused this key."));
    ui.click("mcp-anyway");

    ui.wait("the hub to be asked again", |_| asked.count("tool_server_save") == 2);
    let save = asked.last("tool_server_save").unwrap();
    assert_eq!((save["of"]["id"].as_str(), save["when"].as_str()), (Some("runbooks"), Some("anyway")));
}

#[gpui_kit::test]
fn a_panel_thats_longer_with_the_reason_why_has_its_end_in_sight(cx: &mut TestAppContext) {
    let serving = TestHub::start_tool_server(ToolServerScript {
        asks: ToolServerAsks::Answers(401),
        ..ToolServerScript::default()
    });
    let hub = super::tool_sign_in::project_hub();
    for at in 1..=16 {
        let mut server = tool_server(&format!("server-{at:02}"));
        if at == 16 {
            server.url = ToolServerUrl::stored(serving.server().as_str().to_string());
        }
        hub.tool_servers().add(&server);
    }
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.click("settings-page-project-repo-1");
    ui.click("settings-page-mcp");
    ui.wait("their rows", |ui| ui.has("mcp-more-server-16"));
    ui.scroll("settings-body", ScrollDelta::Pixels(point(px(0.0), px(-10_000.0))));
    let ends = |ui: &mut Ui<'_>| (ui.bounds("mcp-panel").bottom(), ui.bounds("settings-body").bottom());
    edit(&mut ui, &"server-16".into());
    ui.bring_the_next_frame();
    let (panel, page) = ends(&mut ui);
    assert!(panel <= page, "as it opens: {panel:?}, {page:?}");
    type_in(&mut ui, "mcp-key", KEY);

    ui.click("mcp-panel-go");
    ui.wait("the hub's answer", |ui| ui.has("mcp-anyway"));
    assert_eq!(buttons(&mut ui), ("Try again".to_string(), Some("Save anyway".to_string())));
    ui.bring_the_next_frame();

    let (panel, page) = ends(&mut ui);
    assert!(panel <= page, "with the reason: {panel:?}, {page:?}");
}

/// The panel goes by client-core's `is_asked` table, which has the hub save a change to only the name without asking.
#[gpui_kit::test]
fn the_panel_says_the_server_is_asked_only_where_the_hub_asks_it_and_cancel_lets_go_of_the_save(
    cx: &mut TestAppContext,
) {
    let hub = super::tool_sign_in::project_hub();
    hub.tool_servers().add(&tool_server("runbooks"));
    hub.wire().hold_forever(|r| matches!(r, ClientRequest::ToolServerSave(_)));
    let asked = hub.asked();
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.click("settings-page-project-repo-1");
    ui.click("settings-page-mcp");
    ui.wait("its row", |ui| ui.has("mcp-more-runbooks"));

    edit(&mut ui, &"runbooks".into());
    type_in(&mut ui, "mcp-name", "Northwind");
    ui.click("mcp-panel-go");
    assert!(ui.off("mcp-panel-go") && !ui.has("mcp-asking"));
    // It's sent on a separate thread, and one let go of before it's sent sends nothing, so the hub has it first.
    crate::support::wait_until("the hub to have the save", || asked.count("tool_server_save") == 1);
    ui.click("mcp-cancel");

    ui.wait("it to be let go of", |_| asked.count("tool_server_save_cancel") == 1);
    assert_eq!(asked.count("tool_server_save"), 1);
}

#[gpui_kit::test]
fn a_hub_with_global_servers_shows_no_controls_to_change_them(cx: &mut TestAppContext) {
    let hub = super::tool_sign_in::project_hub();
    hub.tool_servers().add(&tool_server("legacy"));
    hub.wire().before_project_server_settings();
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.click("settings-page-project-repo-1");
    ui.click("settings-page-mcp");
    assert!(ui.off("mcp-add") && !ui.has("mcp-more-legacy"));
}
