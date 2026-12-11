#![cfg(test)]

use std::path::PathBuf;

use desktop::app::AppView;
use gpui_kit::{AppContext as _, SharedString, TestAppContext};
use hub::{ToolServerAsks, ToolServerScript};
use protocol::model::{ToolServer, ToolServerAuth, ToolServerAuthGiven, ToolServerId, ToolServerKey};
use test_hub::TestHub;

use super::git_app::label_of;
use super::settings_showing;
use super::tool_server_saves::filled_in_on;
use super::tool_sign_in::{added_elsewhere, in_servers, open_to_anyone, the_hubs, to_servers};
use crate::support::{MENU, Serving, TestDaemon, Ui, direct_source, files_holding};

const URL: &str = "https://mcp.example.com/mcp";
pub(super) const KEY: &str = "a-made-up-key";

pub(super) const SIGN_IN_WAY: &str = "Sign in, In your browser";
pub(super) const KEY_WAY: &str = "Key, Sent with every request";
pub(super) const NONE_WAY: &str = "None, Anyone can use it";

pub(super) const SIGN_IN_CHOSEN: &str = "Authentication: Sign in";

pub(super) fn with_key() -> ToolServerAuthGiven {
    ToolServerAuthGiven::Key { header: "Authorization".into(), key: ToolServerKey::new(KEY) }
}

pub(super) fn row(id: &ToolServerId) -> SharedString {
    format!("mcp-server-{id}").into()
}

pub(super) fn more(id: &ToolServerId) -> SharedString {
    format!("mcp-more-{id}").into()
}

pub(super) fn named(ui: &Ui<'_>, name: &str) -> Option<ToolServer> {
    ui.view().records().tool_servers().iter().find(|server| server.name.as_str() == name).cloned()
}

pub(super) fn type_in(ui: &mut Ui<'_>, id: &'static str, typed: &str) {
    ui.click(id);
    ui.press("secondary-a");
    ui.paste_text(typed);
}

pub(super) fn fill_in(ui: &mut Ui<'_>, name: &str, url: &str) {
    ui.click("mcp-add");
    assert_eq!(label_of(ui, "mcp-way"), SIGN_IN_CHOSEN);
    ui.paste_text(name);
    assert!(ui.off("mcp-panel-go"), "until there's a URL");
    type_in(ui, "mcp-url", url);
}

pub(super) fn choose(ui: &mut Ui<'_>, way: &str) {
    ui.click("mcp-way");
    ui.click_menu_item(way);
}

#[gpui_kit::test]
fn a_server_is_added_with_a_key_only_the_hub_keeps_or_with_neither_and_a_name_thats_taken_says_so(
    cx: &mut TestAppContext,
) {
    let (hub, serving) = (TestHub::new(), open_to_anyone());
    let (client_dir, source) = direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source);
    to_servers(&mut ui);
    assert!(ui.has("mcp-none-added"));
    let linear = added_elsewhere(&hub, "elsewhere", "Linear", URL, ToolServerAuthGiven::Neither);
    ui.wait("the server another client added", |ui| ui.has(row(&linear)) && !ui.has("mcp-none-added"));

    fill_in(&mut ui, "linear", serving.server().as_str());
    assert!(ui.off("mcp-add"), "while a panel is open");
    choose(&mut ui, KEY_WAY);
    assert!(ui.off("mcp-panel-go"), "until there's a key");
    ui.paste_text(KEY);
    ui.click("mcp-panel-go");
    ui.wait("the hub's refusal", |ui| ui.has("mcp-refused"));
    let refused = "Couldn't add it: agents would call linear and the MCP server Linear the same, Linear";
    assert!(ui.shows_label("mcp-panel", refused));
    assert!(serving.asked().is_empty(), "a name that's taken: nothing is asked");
    assert_eq!(the_hubs(&hub), ["Linear"], "a name that's taken: nothing is added");

    type_in(&mut ui, "mcp-name", "Runbooks");
    ui.press("enter");
    ui.wait("the server with a key", |ui| named(ui, "Runbooks").is_some() && !ui.has("mcp-panel"));
    let runbooks = named(&ui, "Runbooks").unwrap();
    assert!(matches!(&runbooks.auth, ToolServerAuth::Key { header } if header.as_str() == "Authorization"));
    assert!(ui.shows_label(&row(&runbooks.id), "Key"));
    assert_eq!(files_holding(client_dir.path(), KEY, ""), Vec::<PathBuf>::new(), "nothing else has the key");
    assert_eq!(hub.tool_servers().secrets_holding(KEY), 1, "the hub's tool servers do");

    fill_in(&mut ui, "Docs", serving.server().as_str());
    choose(&mut ui, NONE_WAY);
    assert!(!ui.has("mcp-key") && !ui.has("mcp-header"));
    ui.click("mcp-panel-go");
    ui.wait("the server with neither", |ui| named(ui, "Docs").is_some() && !ui.has("mcp-panel"));
    assert_eq!(named(&ui, "Docs").unwrap().auth, ToolServerAuth::Neither);
    assert_eq!(the_hubs(&hub), ["Docs", "Linear", "Runbooks"]);
}

#[gpui_kit::test]
fn changing_how_a_server_knows_you_keeps_its_name_and_url_and_drops_the_key_and_a_refusal(cx: &mut TestAppContext) {
    let (hub, serving) = (TestHub::new(), open_to_anyone());
    let mut ui = in_servers(cx, &hub);
    let linear = added_elsewhere(&hub, "elsewhere", "Linear", URL, ToolServerAuthGiven::Neither);
    ui.wait("the server another client added", |ui| ui.has(row(&linear)));
    fill_in(&mut ui, "linear", serving.server().as_str());
    choose(&mut ui, KEY_WAY);
    ui.paste_text(KEY);
    assert!(ui.on("mcp-panel-go"));

    choose(&mut ui, SIGN_IN_WAY);

    assert!(!ui.has("mcp-key") && !ui.has("mcp-header"));
    assert!(ui.on("mcp-panel-go"), "with the name and the URL");
    choose(&mut ui, KEY_WAY);
    assert!(ui.off("mcp-panel-go"), "the key went");
    ui.paste_text(KEY);
    ui.press("enter");
    ui.wait("the hub's refusal", |ui| ui.has("mcp-refused"));
    choose(&mut ui, NONE_WAY);
    assert!(!ui.has("mcp-refused"), "it was of the way before");
    ui.click("mcp-panel-go");
    ui.wait("the same refusal", |ui| ui.has("mcp-refused"));
    let refused = "Couldn't add it: agents would call linear and the MCP server Linear the same, Linear";
    assert_eq!(label_of(&mut ui, "mcp-refused"), refused);
    type_in(&mut ui, "mcp-name", "Docs");
    ui.press("enter");
    ui.wait("the server", |ui| named(ui, "Docs").is_some() && !ui.has("mcp-panel"));
    let docs = named(&ui, "Docs").unwrap();
    assert_eq!((docs.url.as_str(), docs.auth), (serving.server().as_str(), ToolServerAuth::Neither));
}

#[gpui_kit::test]
fn a_panel_keeps_whats_typed_while_theres_no_hub_and_adds_it_once_theres_one_again(cx: &mut TestAppContext) {
    let mut daemon = TestDaemon::new();
    let serving = Serving::with(ToolServerScript { asks: ToolServerAsks::Nothing, ..ToolServerScript::default() });
    // Started for the app to connect to, since the app then has no daemon to start one with.
    daemon.client();
    let real = daemon.without_a_daemon();
    let mut ui = Ui::open(cx, &daemon);
    to_servers(&mut ui);
    fill_in(&mut ui, "Runbooks", &serving.url());
    choose(&mut ui, KEY_WAY);
    ui.paste_text(KEY);
    assert!(ui.on("mcp-panel-go"));

    ui.lose_the_hub(&daemon);

    ui.wait("no hub to ask", |ui| ui.off("mcp-panel-go"));
    assert!(ui.has("mcp-panel"), "the panel stays");
    local_hub::connect_or_start(&daemon.hub.paths, &real, "test").unwrap();
    // As Try again does, which Settings covers.
    ui.cx.update_entity(&ui.view.clone(), AppView::connect);
    ui.wait("a hub to ask", |ui| ui.on("mcp-panel-go"));
    ui.click("mcp-panel-go");
    ui.wait("it to be added", |ui| named(ui, "Runbooks").is_some() && !ui.has("mcp-panel"));
    assert_eq!(files_holding(daemon.dir.path(), KEY, "").len(), 1, "with the key that was typed");
}

#[gpui_kit::test]
fn a_servers_menu_removes_it_once_asked_forgetting_its_key(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let mut ui = in_servers(cx, &hub);
    added_elsewhere(&hub, "docs", "Docs", URL, ToolServerAuthGiven::Neither);
    let server = added_elsewhere(&hub, "runbooks", "Runbooks", URL, with_key());
    ui.wait("its row", |ui| ui.has(more(&server)));

    ui.click(more(&server));
    ui.click_menu_item("Remove");
    ui.wait("the question", |ui| ui.asked().is_some());
    ui.click("remove-mcp-server-keep");
    ui.wait_for_every_call();
    assert_eq!(hub.tool_servers().secrets_holding(KEY), 1, "nothing is forgotten without asking");
    ui.click(more(&server));
    ui.click_menu_item("Remove");
    ui.wait("the question", |ui| ui.asked().is_some());
    ui.click("remove-mcp-server-act");

    ui.wait("its row gone", |ui| !ui.has(row(&server)));
    assert_eq!(the_hubs(&hub), ["Docs"]);
    assert_eq!(hub.tool_servers().secrets_holding(KEY), 0, "the hub forgot its key");
}

#[gpui_kit::test]
fn escape_closes_a_menu_then_its_panel_then_settings(cx: &mut TestAppContext) {
    let (_hub, mut ui) = filled_in_on(cx, TestHub::new());
    ui.click("mcp-way");
    ui.wait("the menu", |ui| ui.has(MENU));

    ui.press("escape");

    ui.wait("the menu to close", |ui| !ui.has(MENU));
    assert!(ui.has("mcp-panel"), "the menu: the panel stays open");
    ui.click("mcp-key");
    ui.press("escape");
    assert!(!ui.has("mcp-panel"), "the key's field: the panel closes");
    assert!(settings_showing(&mut ui), "the key's field: Settings stays");
    ui.click("mcp-add");
    ui.press("escape");
    assert!(!ui.has("mcp-panel"), "the name's field: the panel closes");
    ui.press("escape");
    assert!(!settings_showing(&mut ui), "no panel: Settings closes");
}
