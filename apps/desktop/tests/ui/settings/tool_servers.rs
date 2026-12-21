#![cfg(test)]

use std::path::PathBuf;

use desktop::app::AppView;
use gpui_kit::{AppContext as _, SharedString, TestAppContext, px, size};
use hub::{ToolServerAsks, ToolServerScript};
use protocol::model::{ToolServer, ToolServerAuth, ToolServerAuthGiven, ToolServerId, ToolServerKey};

use super::git_app::label_of;
use super::settings_showing;
use super::tool_server_saves::filled_in_on;
use super::tool_sign_in::{added_elsewhere, in_servers, open_to_anyone, the_hubs, to_servers};
use crate::support::{Serving, TestDaemon, Ui, direct_source, files_holding};

const URL: &str = "https://mcp.example.com/mcp";
pub(super) const KEY: &str = "a-made-up-key";

pub(super) const SIGN_IN_WAY: &str = "mcp-way-sign-in";
pub(super) const KEY_WAY: &str = "mcp-way-key";
pub(super) const NONE_WAY: &str = "mcp-way-none";

pub(super) const SIGN_IN_CHOSEN: &str = "Sign in";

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
    ui.paste_text(url);
    assert_eq!(label_of(ui, SIGN_IN_WAY), SIGN_IN_CHOSEN);
    assert!(ui.off("mcp-panel-go"), "until there's a name");
    type_in(ui, "mcp-name", name);
}

pub(super) fn choose(ui: &mut Ui<'_>, way: &'static str) {
    ui.click(way);
}

#[gpui_kit::test]
fn a_server_is_added_with_a_key_only_the_hub_keeps_or_with_neither_and_a_name_thats_taken_says_so(
    cx: &mut TestAppContext,
) {
    let (hub, serving) = (super::tool_sign_in::project_hub(), open_to_anyone());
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
    assert!(ui.off("mcp-panel-go"), "the name as agents see it is taken");
    ui.press("enter");
    assert!(label_of(&mut ui, "mcp-conflict").contains("roundhouse already has a server called Linear"));
    assert!(serving.asked().is_empty(), "a name that's taken: nothing is asked");
    assert_eq!(the_hubs(&hub), ["Linear"], "a name that's taken: nothing is added");

    type_in(&mut ui, "mcp-name", "Runbooks");
    ui.press("enter");
    ui.wait("the Runbooks row", |ui| {
        !ui.has("mcp-panel") && named(ui, "Runbooks").is_some_and(|server| ui.has(row(&server.id)))
    });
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
fn changing_how_a_server_knows_you_keeps_its_name_and_url_and_drops_the_key(cx: &mut TestAppContext) {
    let (hub, serving) = (super::tool_sign_in::project_hub(), open_to_anyone());
    let mut ui = in_servers(cx, &hub);
    fill_in(&mut ui, "Docs", serving.server().as_str());
    choose(&mut ui, KEY_WAY);
    ui.paste_text(KEY);
    assert!(ui.on("mcp-panel-go"));

    choose(&mut ui, SIGN_IN_WAY);

    assert!(!ui.has("mcp-key") && !ui.has("mcp-header"));
    assert!(ui.on("mcp-panel-go"), "with the name and the URL");
    choose(&mut ui, KEY_WAY);
    assert!(ui.off("mcp-panel-go"), "the key went");
    choose(&mut ui, NONE_WAY);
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
    let project = test_hub::add_checkout(&daemon.client(), &daemon.repo());
    let real = daemon.without_a_daemon();
    let mut ui = Ui::open(cx, &daemon);
    super::open_settings(&mut ui);
    ui.click(format!("settings-page-project-{}", project.id));
    ui.click("settings-page-mcp");
    fill_in(&mut ui, "Runbooks", &serving.url());
    choose(&mut ui, KEY_WAY);
    ui.paste_text(KEY);
    assert!(ui.on("mcp-panel-go"));

    ui.lose_the_hub(&daemon);

    ui.wait("no hub to ask", |ui| ui.off("mcp-panel-go"));
    assert!(ui.has("mcp-panel"), "the panel stays");
    local_hub::connect_or_start(daemon.runtime(), &daemon.hub.paths, &real, "test").unwrap();
    // As Try again does, which Settings covers.
    ui.cx.update_entity(&ui.view.clone(), AppView::connect);
    ui.wait("a hub to ask", |ui| ui.on("mcp-panel-go"));
    ui.click("mcp-panel-go");
    ui.wait("it to be added", |ui| named(ui, "Runbooks").is_some() && !ui.has("mcp-panel"));

    // Model discovery can remove a worker's directory between listing it and opening it.
    local_hub::stop_hub(daemon.runtime(), &daemon.hub.paths).unwrap();
    assert_eq!(files_holding(daemon.dir.path(), KEY, "").len(), 1, "with the key that was typed");
}

#[gpui_kit::test]
fn a_servers_menu_removes_it_once_asked_forgetting_its_key(cx: &mut TestAppContext) {
    let hub = super::tool_sign_in::project_hub();
    let mut ui = in_servers(cx, &hub);
    added_elsewhere(&hub, "docs", "Docs", URL, ToolServerAuthGiven::Neither);
    let server = added_elsewhere(&hub, "runbooks", "Runbooks", URL, with_key());
    ui.wait("its row", |ui| ui.has(more(&server)));

    ui.click(more(&server));
    ui.click_menu_item("Remove…");
    ui.wait("the question", |ui| ui.asked().is_some());
    ui.click("remove-mcp-server-keep");
    ui.wait_for_commands();
    assert_eq!(hub.tool_servers().secrets_holding(KEY), 1, "nothing is forgotten without asking");
    ui.click(more(&server));
    ui.click_menu_item("Remove…");
    ui.wait("the question", |ui| ui.asked().is_some());
    ui.click("remove-mcp-server-act");

    ui.wait("its row gone", |ui| !ui.has(row(&server)));
    assert_eq!(the_hubs(&hub), ["Docs"]);
    assert_eq!(hub.tool_servers().secrets_holding(KEY), 0, "the hub forgot its key");
}

#[gpui_kit::test]
fn escape_closes_the_dialog_then_settings(cx: &mut TestAppContext) {
    let (_hub, mut ui) = filled_in_on(cx, super::tool_sign_in::project_hub());
    ui.click("mcp-key");
    ui.press("escape");
    assert!(!ui.has("mcp-panel"), "the key's field: the panel closes");
    assert!(settings_showing(&mut ui), "the key's field: Settings stays");
    ui.click("mcp-add");
    assert!(ui.has("mcp-url"));
    ui.press("escape");
    assert!(!ui.has("mcp-url") && settings_showing(&mut ui), "only the search dialog closes");
    ui.press("escape");
    assert!(!settings_showing(&mut ui), "no panel: Settings closes");
}

#[gpui_kit::test]
fn two_projects_can_use_the_same_name_and_url_with_independent_credentials(cx: &mut TestAppContext) {
    let hub = super::tool_sign_in::project_hub();
    let other = hub.project("other");
    let serving = super::tool_server_check::refusing();
    let server = serving.server();
    let first = added_elsewhere(&hub, "first", "Linear", server.as_str(), with_key());
    let mut ui = in_servers(cx, &hub);
    ui.wait("the first account", |ui| ui.has(row(&first)));
    ui.click(format!("settings-page-project-{other}"));
    ui.click("settings-page-mcp");
    assert!(!ui.has(row(&first)) && ui.has("mcp-none-added"));

    fill_in(&mut ui, "Linear", server.as_str());
    choose(&mut ui, KEY_WAY);
    ui.paste_text("second-key");
    ui.click("mcp-panel-go");
    ui.wait("the failed check", |ui| ui.has("mcp-anyway"));
    ui.click("mcp-anyway");
    ui.wait("another account", |ui| !ui.has("mcp-panel") && !ui.has("mcp-none-added"));
    let records = ui.view().records().clone();
    let mut servers = records.tool_servers_in(records.project(&other).unwrap());
    let second = servers.next().unwrap();
    assert!(servers.next().is_none() && second.id != first && ui.has(row(&second.id)));
    assert_eq!(hub.tool_servers().secrets_holding("second-key"), 1);

    ui.click(more(&second.id));
    ui.click_menu_item("Remove…");
    assert_eq!(ui.asked().unwrap().0, "Remove Linear from other?");
    ui.click("remove-mcp-server-act");
    ui.wait("the second account to go", |ui| ui.has("mcp-none-added"));
    assert_eq!(hub.tool_servers().secrets_holding("second-key"), 0);
    assert_eq!(hub.tool_servers().secrets_holding(KEY), 1);
    ui.click("settings-page-project-repo-1");
    ui.click("settings-page-mcp");
    assert!(ui.has(row(&first)) && !ui.has(row(&second.id)));
}

#[gpui_kit::test]
fn the_servers_subtitle_tracks_the_project_sidebar_and_the_empty_list(cx: &mut TestAppContext) {
    let hub = super::tool_sign_in::project_hub();
    let mut ui = in_servers(cx, &hub);
    assert!(ui.has("mcp-subtitle"));
    let id = added_elsewhere(&hub, "docs", "Docs", URL, ToolServerAuthGiven::Neither);
    ui.wait("the server", |ui| ui.has(row(&id)));
    assert!(!ui.has("mcp-subtitle"));

    for width in [699.0, 480.0, 700.0] {
        ui.cx.simulate_window_resize(ui.handle, size(px(width), px(760.0)));
        assert_eq!(ui.has("mcp-subtitle"), width < 700.0);
    }
    ui.click("settings-all");
    assert!(ui.has("mcp-subtitle"));
}

#[gpui_kit::test]
fn the_host_moves_under_the_name_only_below_640_points_of_list_space(cx: &mut TestAppContext) {
    let hub = super::tool_sign_in::project_hub();
    let mut ui = in_servers(cx, &hub);
    let id = added_elsewhere(&hub, "docs", "Docs", URL, ToolServerAuthGiven::Neither);
    ui.wait("the server", |ui| ui.has(row(&id)));
    let mut at = |width| {
        ui.cx.simulate_window_resize(ui.handle, size(px(width), px(760.0)));
        let server = ui.bounds(row(&id));
        assert_eq!(server.right(), ui.bounds("mcp-add").right());
        server.size
    };

    let wide = at(1650.0);
    assert_eq!(wide.width, px(880.0));
    // The two sidebars take 290 and 220 points, the page margins another 64.
    assert_eq!(at(1214.0), size(px(640.0), wide.height));
    let compact = at(1213.0);
    assert!(compact.height > wide.height);
    for width in [920.0, 919.0, 700.0, 699.0, 480.0] {
        assert_eq!(at(width).height, compact.height);
    }
    assert_eq!(at(1650.0), wide);
}
