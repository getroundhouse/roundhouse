#![cfg(test)]

use std::path::PathBuf;

use fetching::serving::NOWHERE;
use gpui_kit::TestAppContext;
use protocol::model::{ToolServerAuth, ToolServerAuthGiven};
use test_hub::{TestHub, ToolServerAsks, ToolServerGate, ToolServerScript, ToolServerStandIn};

use super::git_app::label_of;
use super::open_settings;
use super::tool_server_edit::edit;
use super::tool_servers::{KEY, KEY_WAY, NONE_WAY, choose, fill_in, more, named, type_in, with_key};
use super::tool_sign_in::{added_elsewhere, in_servers, open_to_anyone, refused, the_hubs, to_servers};
use crate::support::{Ui, direct_source, files_holding};

const REFUSED_KEY: &str = "Runbooks refused this key.";

pub(super) fn buttons(ui: &mut Ui<'_>) -> (String, Option<String>) {
    let goes = label_of(ui, "mcp-panel-go");
    (goes, ui.has("mcp-anyway").then(|| label_of(ui, "mcp-anyway")))
}

fn added(ui: &mut Ui<'_>, name: &str) {
    ui.wait("it to be added or saved", |ui| named(ui, name).is_some() && !ui.has("mcp-panel"));
}

pub(super) fn refusing() -> ToolServerStandIn {
    TestHub::start_tool_server(ToolServerScript { asks: ToolServerAsks::Answers(401), ..ToolServerScript::default() })
}

fn fill_in_with_a_key(ui: &mut Ui<'_>, serving: &ToolServerStandIn) {
    fill_in(ui, "Runbooks", serving.server().as_str());
    choose(ui, KEY_WAY);
    ui.paste_text(KEY);
}

fn held_by(gate: &ToolServerGate) -> ToolServerStandIn {
    TestHub::start_tool_server(ToolServerScript {
        asks: ToolServerAsks::Nothing,
        server_after: Some(gate.clone()),
        ..ToolServerScript::default()
    })
}

#[gpui_kit::test]
fn a_server_is_asked_for_its_tools_before_its_added_with_its_panel_off_and_nothing_is_added_once_thats_let_go_of(
    cx: &mut TestAppContext,
) {
    let gate = ToolServerGate::closed();
    let (hub, serving) = (super::tool_sign_in::project_hub(), held_by(&gate));
    let mut ui = in_servers(cx, &hub);
    let url = serving.server();
    let url = url.as_str();
    let host = url.strip_prefix("http://").unwrap().split('/').next().unwrap();
    let says = format!("Asking {host} for its tools");
    let asked = |ui: &mut Ui<'_>| {
        assert_eq!(label_of(ui, "mcp-asking"), says);
        assert!(ui.off("mcp-panel-go") && ui.has("mcp-way-none"));
        assert_eq!(buttons(ui), ("Add server".to_string(), None));
    };

    fill_in(&mut ui, "Docs", url);
    choose(&mut ui, NONE_WAY);
    ui.click("mcp-panel-go");
    asked(&mut ui);
    ui.click("mcp-cancel");
    assert!(!ui.has("mcp-panel") && ui.on("mcp-add"));

    fill_in(&mut ui, "Docs", url);
    choose(&mut ui, NONE_WAY);
    ui.click("mcp-panel-go");
    asked(&mut ui);
    ui.press("escape");
    ui.click("settings-back");
    open_settings(&mut ui);
    ui.click("settings-page-project-repo-1");
    ui.click("settings-page-mcp");
    assert!(!ui.has("mcp-panel"));
    gate.open();
    ui.wait_for_every_call();
    assert_eq!(the_hubs(&hub), Vec::<String>::new(), "nothing is added once it's let go of");

    let gate = ToolServerGate::closed();
    serving.change(|script| {
        script.server_after = Some(gate.clone());
        script.asks = ToolServerAsks::Answers(401);
    });
    fill_in(&mut ui, "Docs", url);
    choose(&mut ui, NONE_WAY);
    ui.click("mcp-name");
    ui.press("end");
    ui.press("enter");
    asked(&mut ui);
    ui.input(" Two");
    gate.open();
    assert_eq!(refused(&mut ui), "Docs asks who you are, so it needs a sign-in or a key.");
    ui.click("mcp-anyway");
    added(&mut ui, "Docs");
    assert_eq!(the_hubs(&hub), ["Docs"], "as it was typed before it was asked");
}

#[gpui_kit::test]
fn a_server_that_refuses_its_key_says_so_and_its_tried_again_changed_or_added_anyway(cx: &mut TestAppContext) {
    let (hub, serving) = (super::tool_sign_in::project_hub(), refusing());
    let (client_dir, source) = direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source);
    to_servers(&mut ui);
    fill_in_with_a_key(&mut ui, &serving);

    ui.click("mcp-panel-go");
    assert_eq!(refused(&mut ui), REFUSED_KEY);
    let asked_again = ("Try again".to_string(), Some("Add anyway".to_string()));
    assert_eq!(buttons(&mut ui), asked_again);
    let asked = || serving.asked().len();
    let once = asked();
    ui.click("mcp-key");
    ui.press("enter");
    ui.wait("it to be asked again", |_| asked() == 2 * once);
    assert_eq!(refused(&mut ui), REFUSED_KEY);
    assert_eq!(buttons(&mut ui), asked_again);

    for field in ["mcp-name", "mcp-url", "mcp-header", "mcp-key"] {
        ui.click(field);
        ui.press("end");
        ui.input("s");
        assert!(!ui.has("mcp-refused"), "{field}: it's of what there was");
        assert_eq!(buttons(&mut ui), ("Add server".to_string(), None), "{field}");
        ui.press("backspace");
        ui.press("enter");
        assert_eq!(refused(&mut ui), REFUSED_KEY, "{field}: as it was, with its key");
    }
    choose(&mut ui, NONE_WAY);
    assert_eq!((ui.has("mcp-refused"), buttons(&mut ui)), (false, ("Add server".to_string(), None)));
    choose(&mut ui, KEY_WAY);
    ui.paste_text(KEY);
    ui.click("mcp-panel-go");
    assert_eq!(refused(&mut ui), REFUSED_KEY);
    assert_eq!(
        (the_hubs(&hub), hub.tool_servers().secrets_holding(KEY), files_holding(client_dir.path(), KEY, "")),
        (vec![], 0, Vec::<PathBuf>::new())
    );

    ui.click("mcp-anyway");

    added(&mut ui, "Runbooks");
    assert_eq!(files_holding(client_dir.path(), KEY, ""), Vec::<PathBuf>::new(), "nothing else has the key");
    assert_eq!(hub.tool_servers().secrets_holding(KEY), 1, "the hub's tool servers do");
}

#[gpui_kit::test]
fn a_server_that_takes_its_key_the_next_time_is_added_and_a_key_goes_as_its_panel_does(cx: &mut TestAppContext) {
    let (hub, serving) = (super::tool_sign_in::project_hub(), refusing());
    let mut ui = in_servers(cx, &hub);
    fill_in_with_a_key(&mut ui, &serving);
    ui.click("mcp-panel-go");
    assert_eq!(refused(&mut ui), REFUSED_KEY);

    ui.click("mcp-cancel");
    fill_in(&mut ui, "Runbooks", serving.server().as_str());
    choose(&mut ui, KEY_WAY);

    assert!(ui.off("mcp-panel-go"), "what was typed of the key went");
    ui.paste_text(KEY);
    ui.press("enter");
    assert_eq!(refused(&mut ui), REFUSED_KEY);
    serving.change(|script| script.asks = ToolServerAsks::Nothing);
    ui.click("mcp-panel-go");
    added(&mut ui, "Runbooks");
    let asked = serving.asked();
    let key = format!("Bearer {KEY}");
    assert!(asked.iter().all(|asked| asked.headers["authorization"] == key.as_str()), "each with the key");
}

#[gpui_kit::test]
fn an_edit_is_checked_where_it_changes_what_the_server_is_sent_and_is_saved_anyway(cx: &mut TestAppContext) {
    let (hub, serving) = (super::tool_sign_in::project_hub(), refusing());
    let mut ui = in_servers(cx, &hub);
    let runbooks = added_elsewhere(&hub, "runbooks", "Runbooks", serving.server().as_str(), with_key());
    ui.wait("its row", |ui| ui.has(more(&runbooks)));

    edit(&mut ui, &runbooks);
    type_in(&mut ui, "mcp-name", "Northwind");
    ui.press("enter");
    added(&mut ui, "Northwind");
    assert!(serving.asked().is_empty());

    edit(&mut ui, &runbooks);
    type_in(&mut ui, "mcp-header", "X-Key");
    ui.press("enter");
    assert_eq!(refused(&mut ui), "Northwind refused this key.");
    assert_eq!(buttons(&mut ui), ("Try again".to_string(), Some("Save anyway".to_string())));
    assert_eq!(serving.asked()[0].headers["x-key"], KEY);
    let header = |ui: &Ui<'_>| match named(ui, "Northwind").unwrap().auth {
        ToolServerAuth::Key { header } => header.as_str().to_owned(),
        other => panic!("{other:?}"),
    };
    assert_eq!(header(&ui), "Authorization", "nothing changes");
    ui.click("mcp-anyway");
    ui.wait("its header", |ui| header(ui) == "X-Key" && !ui.has("mcp-panel"));

    edit(&mut ui, &runbooks);
    choose(&mut ui, NONE_WAY);
    ui.click("mcp-panel-go");
    assert_eq!(refused(&mut ui), "Northwind asks who you are, so it needs a sign-in or a key.");
    serving.change(|script| script.asks = ToolServerAsks::Nothing);
    ui.click("mcp-panel-go");
    ui.wait("neither", |ui| named(ui, "Northwind").unwrap().auth == ToolServerAuth::Neither && !ui.has("mcp-panel"));
}

#[gpui_kit::test]
fn a_server_that_cant_be_reached_says_so_and_one_the_hub_wont_have_is_refused_as_it_would_be(cx: &mut TestAppContext) {
    let hub = super::tool_sign_in::project_hub();
    let mut ui = in_servers(cx, &hub);
    fill_in(&mut ui, "Docs", &format!("{NOWHERE}/mcp"));
    choose(&mut ui, NONE_WAY);
    ui.click("mcp-panel-go");
    let nobody = NOWHERE.trim_start_matches("http://");
    assert_eq!(refused(&mut ui), format!("The hub can't reach {nobody}. Connection refused."));

    let open = open_to_anyone();
    added_elsewhere(&hub, "docs", "Docs", open.server().as_str(), ToolServerAuthGiven::Neither);
    ui.wait("the name another client took", |ui| ui.has("mcp-conflict"));
    assert!(ui.off("mcp-anyway") && ui.off("mcp-panel-go"));
}
