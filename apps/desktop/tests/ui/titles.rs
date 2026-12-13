#![cfg(test)]

use std::sync::Arc;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, SharedString, TestAppContext};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{SessionStatus, Title, TitleSource};
use protocol::worker::{TitleFor, TitleReply};
use test_hub::events::user_prompt;
use test_hub::{Asked, TestHub};

use crate::support::{Ui, one_chat, open_on_the_chat, scripted_workspace};

fn rename(ui: &mut Ui, id: &str) {
    ui.right_click(SharedString::from(id.to_string()));
    ui.click_label("Rename…");
}

fn last_title(asked: &Asked, method: &str) -> Option<String> {
    asked.last(method)?.get("title")?.as_str().map(str::to_string)
}

#[gpui_kit::test]
fn the_first_prompt_titles_the_workspace_and_a_rename_replaces_it(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let asked = hub.asked();
    let workspace = hub.workspaces()[0].id.clone();
    let name = hub.workspaces()[0].name.clone();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let row = format!("workspace-{workspace}");
    assert!(ui.shows_label(&row, &name), "the name, until there's a prompt");

    hub.update_workspace(&workspace, |w| w.title = Title::tidied("say:fix the login"));
    ui.wait("the title", |ui| ui.shows_label(&row, "say:fix the login"));

    rename(&mut ui, &row);
    assert!(ui.has_dialog());
    ui.input("Login bug");
    ui.press("enter");
    assert!(!ui.has_dialog());
    ui.wait("the hub to be asked to rename it", |_| {
        last_title(&asked, "workspace_rename").as_deref() == Some("Login bug")
    });
    ui.wait("the new title", |ui| ui.shows_label(&row, "Login bug"));
    assert!(ui.shows_label("workspace-title", "Login bug"), "the header too");

    rename(&mut ui, &row);
    ui.input("Never mind");
    ui.press("escape");
    assert!(!ui.has_dialog());
    ui.wait_for_every_call();
    assert_eq!(asked.count("workspace_rename"), 1);
}

#[gpui_kit::test]
fn a_chat_is_renamed_from_its_tab(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let asked = hub.asked();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let tab = format!("chat-{chat}");
    assert!(ui.shows_label(&tab, "Untitled"), "until it has a title");

    rename(&mut ui, &tab);
    ui.press("enter");
    assert!(ui.has_dialog(), "an empty title keeps the dialog open");
    ui.input("First try");
    ui.click(SharedString::from("rename-confirm"));

    assert!(!ui.has_dialog());
    ui.wait("the hub to be asked to rename the chat", |_| {
        last_title(&asked, "session_rename").as_deref() == Some("First try")
    });
    ui.wait("the chat's new title", |ui| ui.shows_label(&tab, "First try"));

    rename(&mut ui, &tab);
    ui.press("enter");
    assert!(!ui.has_dialog(), "Return alone keeps the title it has");
    ui.wait_for_every_call();
    assert_eq!(last_title(&asked, "session_rename").as_deref(), Some("First try"));
}

/// The scripted hook titles only a prompt that carries its title, after `titled:`, and fails any other, as the CLI does
/// when it isn't logged in.
#[gpui_kit::test]
fn a_new_title_is_asked_for_from_the_header_and_the_rows_menu(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    hub.agent().set_title_hook(Some(Arc::new(|asked: &TitleFor| {
        let title = asked.prompt.split_once("titled:").and_then(|(_, title)| title.lines().next());
        match title {
            Some(title) => Ok(TitleReply { title: title.to_string() }),
            None => Err(ApiError::new(ErrorCode::Worker, "no title to give")),
        }
    })));
    let client = hub.connect("test").unwrap();
    let workspace = hub.workspaces()[0].id.clone();
    let row = format!("workspace-{workspace}");
    assert!(ui.off(SharedString::from("regenerate-title")), "nothing has been asked, so there's none to make");
    ui.paste_text("say:fix the login");
    ui.press("enter");
    ui.wait_idle_with("the answer", |text| text.contains("fix the login"));
    ui.wait("the title", |ui| ui.shows_label(&row, "say:fix the login"));

    ui.click(SharedString::from("regenerate-title"));
    ui.wait("why there's no new title", |ui| {
        ui.view().error.as_deref().is_some_and(|error| error.starts_with("Couldn't regenerate the title: "))
    });
    assert!(ui.shows_label(&row, "say:fix the login"));
    assert!(ui.on(SharedString::from("regenerate-title")), "and can be asked again");

    ui.paste_text("say:and test it titled:Fix and test the login");
    ui.press("enter");
    ui.wait_idle_with("the second answer", |text| text.contains("and test it"));
    ui.right_click(SharedString::from(row.clone()));
    ui.click_label("Regenerate title");
    ui.wait("the new title", |ui| ui.shows_label(&row, "Fix and test the login"));
    assert!(ui.shows_label("workspace-title", "Fix and test the login"), "the header too");

    rename(&mut ui, &row);
    ui.input("Login bug");
    ui.press("enter");
    ui.wait("the typed title", |ui| ui.shows_label(&row, "Login bug"));
    ui.click(SharedString::from("regenerate-title"));
    ui.wait("the title again", |ui| ui.shows_label(&row, "Fix and test the login"));
    let stored = client.workspace_list(false).unwrap().into_iter().find(|w| w.id == workspace).unwrap();
    assert_eq!(stored.title.as_deref(), Some("Fix and test the login"));
}

#[gpui_kit::test]
fn a_title_as_long_as_one_can_be_gives_way_to_the_button_rather_than_pushing_it_out_of_the_header(
    cx: &mut TestAppContext,
) {
    let long = "word ".repeat(24);
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    hub.update_workspace(&workspace, |w| {
        w.title = Some(Title::typed(&long).unwrap());
        w.title_source = TitleSource::ByHand;
    });
    hub.chat(&workspace, SessionStatus::Idle, vec![user_prompt("fix the login")]);
    let mut ui = Ui::open_on(cx, &hub);

    ui.wait("the long title", |ui| ui.shows_label("workspace-title", long.trim()));

    let mut bounds =
        |id: &'static str| ui.cx.update_window(ui.handle, |_, window, _| window.find(id).bounds()).unwrap();
    let (button, header_end) = (bounds("regenerate-title"), bounds("toggle-diff"));
    assert!(button.right() <= header_end.left(), "{button:?} is past the header's end, {header_end:?}");
}
