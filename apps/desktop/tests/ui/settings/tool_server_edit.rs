#![cfg(test)]

use gpui_kit::{TestAppContext, px, size};
use protocol::client::tool_servers::ToolServerEdit;
use protocol::model::{ToolServerAuth, ToolServerAuthGiven, ToolServerId};
use test_hub::{TestHub, ToolServerAsks, ToolServerPerson, ToolServerScript};

use super::git_app::label_of;
use super::tool_servers::{KEY, KEY_WAY, NONE_WAY, SIGN_IN_WAY, choose, fill_in, more, named, row, type_in, with_key};
use super::tool_sign_in::{
    NEEDS_SIGN_IN, WORKS, added_elsewhere, auth_of, in_servers, open_to_anyone, page_opened, refused, refuses_to_renew,
    sent_back_to, signed_in_elsewhere, the_hubs, with_short_tokens,
};
use crate::support::Ui;

const URL_WARNING: &str = "Every app on this hub can see this URL.";
const ANOTHER_SIGN_IN: &str = "That's another server, so you sign in to it. Nothing changes until you have.";

pub(super) fn edit(ui: &mut Ui<'_>, id: &ToolServerId) {
    ui.click(more(id));
    ui.click_menu_item("Edit…");
    ui.wait("its panel", |ui| ui.has("mcp-panel-go"));
}

fn save(ui: &mut Ui<'_>) {
    assert_eq!(label_of(ui, "mcp-panel-go"), "Save");
    ui.click("mcp-panel-go");
    ui.wait("it to be saved", |ui| !ui.has("mcp-panel"));
}

fn url_of(ui: &Ui<'_>, name: &str) -> String {
    named(ui, name).unwrap().url.as_str().to_owned()
}

fn kept(hub: &TestHub, secret: &str) -> usize {
    hub.tool_servers().secrets_holding(secret)
}

#[gpui_kit::test]
fn the_editor_keeps_a_draft_when_the_window_shrinks(cx: &mut TestAppContext) {
    let (hub, serving) = (super::tool_sign_in::project_hub(), open_to_anyone());
    let mut ui = in_servers(cx, &hub);
    let server = added_elsewhere(&hub, "docs", "Docs", serving.server().as_str(), ToolServerAuthGiven::Neither);
    ui.wait("the server", |ui| ui.has(more(&server)));
    assert!(ui.shows_label(&row(&server), "None"));
    ui.press("secondary-f");
    ui.input("mcp");
    ui.frame();
    edit(&mut ui, &server);
    type_in(&mut ui, "mcp-name", "Manuals");
    for width in [960.0, 800.0, 480.0, 1320.0, 480.0] {
        ui.cx.simulate_window_resize(ui.handle, size(px(width), px(760.0)));
        ui.frame();
        assert!(ui.has("mcp-add"), "the editor stays over the list at {width}");
        assert!(ui.visible("mcp-panel-go"));
        let panel = ui.bounds("mcp-panel");
        assert!(panel.left() >= px(0.0) && panel.right() <= px(width), "{panel:?} at {width}");
    }
    save(&mut ui);
    ui.wait("the draft saved after resizing", |ui| named(ui, "Manuals").is_some());
}

#[gpui_kit::test]
fn editing_a_server_checks_its_name_and_preserves_concurrent_changes(cx: &mut TestAppContext) {
    let (hub, serving, elsewhere) = (super::tool_sign_in::project_hub(), open_to_anyone(), open_to_anyone());
    let (url, elsewhere_url) = (serving.server().as_str().to_owned(), elsewhere.server().as_str().to_owned());
    let mut ui = in_servers(cx, &hub);
    added_elsewhere(&hub, "docs", "Docs", &url, ToolServerAuthGiven::Neither);
    let server = added_elsewhere(&hub, "runbooks", "Runbooks", &url, ToolServerAuthGiven::Neither);
    ui.wait("its row", |ui| ui.has(more(&server)));
    edit(&mut ui, &server);
    assert!(!ui.has("mcp-conflict"), "the same URL can serve two accounts");
    type_in(&mut ui, "mcp-name", "Docs");
    assert!(ui.has("mcp-conflict") && ui.off("mcp-panel-go"));
    type_in(&mut ui, "mcp-name", "Docs!");
    type_in(&mut ui, "mcp-url", &format!("{url}?searchApiKey=made-up-0123456789"));
    let shown = ui.texts_shown();
    assert!(shown.contains("Agents read this as “Docs”.") && shown.contains(URL_WARNING));
    assert!(ui.off("mcp-panel-go"));
    type_in(&mut ui, "mcp-name", "Northwind runbooks");
    assert!(!ui.has("mcp-conflict") && ui.texts_shown().contains(URL_WARNING));
    type_in(&mut ui, "mcp-url", &format!("{url}?tools=a"));
    save(&mut ui);

    ui.wait("its new name", |ui| named(ui, "Northwind runbooks").is_some());
    assert_eq!(
        (url_of(&ui, "Northwind runbooks"), named(&ui, "Docs").unwrap().url.as_str()),
        (format!("{url}?tools=a"), url.as_str())
    );
    edit(&mut ui, &server);
    let renamed = ToolServerEdit {
        id: server.clone(),
        name: Some("Elsewhere".into()),
        url: None,
        auth: None,
        saved_anyway: false,
    };
    hub.connect("elsewhere").unwrap().tool_server_edit(renamed).unwrap();
    ui.wait("its name from another app", |ui| named(ui, "Elsewhere").is_some());
    type_in(&mut ui, "mcp-url", &elsewhere_url);
    save(&mut ui);
    // The panel goes on the hub's reply, which client-core has taken in by then, but the window can read its copy of
    // the records before it has.
    let saved = |ui: &Ui<'_>| ui.view().records().tool_server(&server).cloned().unwrap();
    ui.wait("its new address", |ui| saved(ui).url.as_str() == elsewhere_url);
    assert_eq!(saved(&ui).name.as_str(), "Elsewhere", "its name, which this app didn't change, stays");
    edit(&mut ui, &server);
    type_in(&mut ui, "mcp-name", "Northwind runbooks");
    hub.connect("elsewhere").unwrap().tool_server_remove(&server).unwrap();
    ui.wait("its row gone", |ui| !ui.has(row(&server)));
    ui.click("mcp-panel-go");
    assert_eq!(refused(&mut ui), "The hub no longer has this MCP server.");
}

#[gpui_kit::test]
fn a_key_left_empty_is_kept_until_its_for_another_server(cx: &mut TestAppContext) {
    let (hub, serving, moved) = (super::tool_sign_in::project_hub(), open_to_anyone(), open_to_anyone());
    let (url, elsewhere) = (serving.server().as_str().to_owned(), moved.server().as_str().to_owned());
    let mut ui = in_servers(cx, &hub);
    let server = added_elsewhere(&hub, "runbooks", "Runbooks", &url, with_key());
    ui.wait("its row", |ui| ui.has(more(&server)));
    let header = |ui: &Ui<'_>| match named(ui, "Runbooks").unwrap().auth {
        ToolServerAuth::Key { header } => header.as_str().to_owned(),
        other => panic!("{other:?}"),
    };

    edit(&mut ui, &server);
    type_in(&mut ui, "mcp-header", "X-Key");
    type_in(&mut ui, "mcp-name", "Northwind runbooks");
    type_in(&mut ui, "mcp-name", "Runbooks");
    save(&mut ui);
    ui.wait("its header", |ui| header(ui) == "X-Key");
    assert_eq!(kept(&hub, KEY), 1);

    edit(&mut ui, &server);
    type_in(&mut ui, "mcp-url", &elsewhere);
    assert!(ui.off("mcp-panel-go"), "until there's its key");
    type_in(&mut ui, "mcp-url", &format!("{url}?tools=a"));
    assert!(ui.on("mcp-panel-go"), "it's the same server again");
    type_in(&mut ui, "mcp-url", &elsewhere);
    type_in(&mut ui, "mcp-key", "another-made-up-one");
    save(&mut ui);

    ui.wait("its URL", |ui| url_of(ui, "Runbooks") == elsewhere);
    assert_eq!((header(&ui).as_str(), kept(&hub, KEY), kept(&hub, "another-made-up-one")), ("X-Key", 0, 1));
}

#[gpui_kit::test]
fn a_server_stays_signed_in_to_as_its_query_changes_and_until_another_way_is_saved(cx: &mut TestAppContext) {
    let (hub, serving) = (super::tool_sign_in::project_hub(), TestHub::start_tool_server(ToolServerScript::default()));
    let mut ui = in_servers(cx, &hub);
    let linear = signed_in_elsewhere(&hub, &serving);
    ui.wait("its row", |ui| ui.has(more(&linear)));
    let queried = format!("{}?toolsets=core", serving.server().as_str());

    edit(&mut ui, &linear);
    assert_eq!(label_of(&mut ui, "mcp-way-says"), "You stay signed in.");
    type_in(&mut ui, "mcp-url", &queried);
    assert_eq!(label_of(&mut ui, "mcp-way-says"), "You stay signed in.");
    save(&mut ui);
    ui.wait("its URL", |ui| url_of(ui, "Linear") == queried);
    assert_eq!(auth_of(&ui, "Linear"), Some(WORKS));
    assert_eq!(serving.asked_for("POST /token").len(), 1, "it's the sign-in there was");

    edit(&mut ui, &linear);
    choose(&mut ui, KEY_WAY);
    assert!(ui.off("mcp-panel-go"), "until there's a key");
    assert_eq!(auth_of(&ui, "Linear"), Some(WORKS), "nothing is forgotten until it's saved");
    ui.paste_text(KEY);
    serving.change(|script| script.asks = ToolServerAsks::Nothing);
    save(&mut ui);

    ui.wait("its key", |ui| matches!(auth_of(ui, "Linear"), Some(ToolServerAuth::Key { .. })));
    assert_eq!(kept(&hub, KEY), 1);
    assert_eq!(kept(&hub, "\"format\""), 1, "and no other");
    edit(&mut ui, &linear);
    choose(&mut ui, NONE_WAY);
    save(&mut ui);
    ui.wait("neither", |ui| auth_of(ui, "Linear") == Some(ToolServerAuth::Neither));
    assert_eq!(kept(&hub, KEY), 0);
}

#[gpui_kit::test]
fn a_server_that_needs_signing_in_to_isnt_said_to_stay_signed_in_and_still_does_once_its_saved(
    cx: &mut TestAppContext,
) {
    let (hub, serving) = (super::tool_sign_in::project_hub(), with_short_tokens());
    let mut ui = in_servers(cx, &hub);
    let linear = signed_in_elsewhere(&hub, &serving);
    refuses_to_renew(&serving);
    hub.tool_servers().check_sign_ins();
    ui.wait("it to need signing in to", |ui| auth_of(ui, "Linear") == Some(NEEDS_SIGN_IN));

    edit(&mut ui, &linear);
    let way = "Your browser opens on its own page, and the hub renews the sign-in by itself.";
    assert_eq!(label_of(&mut ui, "mcp-way-says"), way);
    type_in(&mut ui, "mcp-name", "Linear (Ada)");
    save(&mut ui);

    ui.wait("its name", |ui| auth_of(ui, "Linear (Ada)") == Some(NEEDS_SIGN_IN));
}

#[gpui_kit::test]
fn a_server_thats_signed_in_to_moves_once_its_signed_in_to_where_it_moves(cx: &mut TestAppContext) {
    let script = ToolServerScript { person: ToolServerPerson::Refuses, ..ToolServerScript::default() };
    let (hub, serving, moved) = (
        super::tool_sign_in::project_hub(),
        TestHub::start_tool_server(ToolServerScript::default()),
        TestHub::start_tool_server(script),
    );
    let mut ui = in_servers(cx, &hub);
    let linear = signed_in_elsewhere(&hub, &serving);
    ui.wait("its row", |ui| ui.has(more(&linear)));
    edit(&mut ui, &linear);
    type_in(&mut ui, "mcp-url", moved.server().as_str());
    type_in(&mut ui, "mcp-name", "Linear (Europe)");
    let typed = |ui: &mut Ui<'_>| {
        assert_eq!(label_of(ui, "mcp-way-says"), ANOTHER_SIGN_IN);
        assert_eq!(label_of(ui, "mcp-panel-go"), "Sign in");
    };
    typed(&mut ui);

    ui.click("mcp-panel-go");
    let page = page_opened(&mut ui, None);
    assert!(ui.shows_label(&row(&linear), "More for Linear (Europe)"));
    assert_eq!(the_hubs(&hub), ["Linear"]);
    sent_back_to(&moved, &page).follow();

    ui.wait("the warning on the saved server", |ui| ui.has("mcp-sign-in-details"));
    assert!(ui.shows_label(&row(&linear), "More for Linear"));
    assert_eq!(label_of(&mut ui, "mcp-auth-status"), "Signed in");
    ui.click("mcp-sign-in-details");
    assert_eq!(label_of(&mut ui, "mcp-sign-in-reason"), "Couldn't sign in: the sign-in was refused");
    assert_eq!(
        (url_of(&ui, "Linear"), auth_of(&ui, "Linear")),
        (serving.server().as_str().to_owned(), Some(WORKS)),
        "nothing changes"
    );
    moved.change(|script| script.person = ToolServerPerson::Approves);
    ui.click("mcp-try-again");
    let again = page_opened(&mut ui, Some(&page));
    assert_eq!(the_hubs(&hub), ["Linear"], "until it's approved");
    sent_back_to(&moved, &again).follow();

    ui.wait("it to have moved", |ui| named(ui, "Linear (Europe)").is_some() && !ui.has("mcp-panel"));
    assert_eq!(
        (url_of(&ui, "Linear (Europe)"), auth_of(&ui, "Linear (Europe)")),
        (moved.server().as_str().to_owned(), Some(WORKS))
    );
    assert_eq!(named(&ui, "Linear (Europe)").unwrap().id, linear, "the same server");
}

#[gpui_kit::test]
fn a_server_with_a_key_is_signed_in_to_from_its_edit_and_then_its_key_is_forgotten(cx: &mut TestAppContext) {
    let (hub, serving) = (super::tool_sign_in::project_hub(), open_to_anyone());
    let server = added_elsewhere(&hub, "t", "Linear", serving.server().as_str(), with_key());
    let mut ui = in_servers(cx, &hub);
    ui.wait("its row", |ui| ui.has(more(&server)));
    edit(&mut ui, &server);
    choose(&mut ui, SIGN_IN_WAY);
    let until = "Your browser opens on its own page. Nothing changes until you've signed in.";
    assert_eq!(label_of(&mut ui, "mcp-way-says"), until);

    ui.click("mcp-panel-go");
    let no_sign_in = "This server has no sign-in. Anyone who can reach it can use it. To save it, choose None, or Key if \
                      it gave you one.";
    assert_eq!(refused(&mut ui), no_sign_in);
    assert_eq!(label_of(&mut ui, SIGN_IN_WAY), "Sign in", "it doesn't move by itself");
    serving.change(|script| script.asks = ToolServerScript::default().asks);
    ui.click("mcp-panel-go");
    let page = page_opened(&mut ui, None);
    assert_eq!(kept(&hub, KEY), 1, "until it's approved");
    sent_back_to(&serving, &page).follow();

    ui.wait("its sign-in", |ui| auth_of(ui, "Linear") == Some(WORKS) && !ui.has("mcp-panel"));
    assert_eq!(kept(&hub, KEY), 0);
}

#[gpui_kit::test]
fn a_url_that_looks_like_it_has_a_key_in_it_says_so_and_stops_nothing(cx: &mut TestAppContext) {
    let serving = open_to_anyone();
    let base_url = serving.server();
    let base = base_url.as_str();
    let keyed = format!("{base}?searchApiKey=made-up-0123456789");
    let hub = super::tool_sign_in::project_hub();
    let asked = hub.asked();
    let mut ui = in_servers(cx, &hub);
    fill_in(&mut ui, "Search", base);
    assert!(!ui.texts_shown().contains(URL_WARNING));

    type_in(&mut ui, "mcp-url", &keyed);
    assert!(ui.texts_shown().contains(URL_WARNING));
    type_in(&mut ui, "mcp-url", base);
    assert!(!ui.texts_shown().contains(URL_WARNING));
    type_in(&mut ui, "mcp-url", &keyed);
    assert!(ui.texts_shown().contains(URL_WARNING));
    choose(&mut ui, NONE_WAY);
    ui.click("mcp-panel-go");
    ui.wait("the Search row", |ui| {
        !ui.has("mcp-panel") && named(ui, "Search").is_some_and(|server| ui.has(more(&server.id)))
    });
    assert_eq!(asked.count("tool_server_save"), 1);
    let search = named(&ui, "Search").unwrap();
    edit(&mut ui, &search.id);
    assert!(ui.texts_shown().contains(URL_WARNING));
    save(&mut ui);
    assert_eq!(asked.count("tool_server_save"), 2);
    assert_eq!(url_of(&ui, "Search"), keyed);
}

#[gpui_kit::test]
fn a_settings_page_keeps_its_room_and_its_way_back_to_search(cx: &mut TestAppContext) {
    let hub = super::tool_sign_in::project_hub();
    let mut ui = in_servers(cx, &hub);
    let project = "settings-page-project-repo-1";
    let servers = "settings-page-mcp";
    for width in [920.0, 919.0, 700.0, 699.0, 480.0] {
        ui.cx.simulate_window_resize(ui.handle, size(px(width), px(760.0)));
        ui.frame();
        assert!(ui.visible("mcp-add"));
        assert!(ui.bounds("settings-body").size.width >= px(480.0));
        assert_eq!(ui.has(project), width >= 920.0);
        assert_eq!(ui.has(servers), width >= 700.0);
    }
    ui.click("settings-back");
    assert!(ui.has(servers) && !ui.has("mcp-add"));
    ui.click("settings-all");
    assert!(ui.has(project) && !ui.has(servers));
    ui.click(project);
    ui.click(servers);
    assert!(ui.has("mcp-add"));

    ui.press("secondary-f");
    ui.input("mcp");
    ui.frame();
    assert!(ui.has(project) && !ui.has("settings-app"));
    ui.click(project);
    assert!(!ui.has("project-general"));
    ui.click(servers);
    assert!(ui.has("mcp-add"));
    ui.press("escape");
    assert!(!ui.has("mcp-add"));
}
