#![cfg(test)]

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, SharedString, TestAppContext};
use protocol::client::{ApiError, ErrorCode};
use protocol::event::EventBody;
use protocol::model::{Seq, SessionStatus, Title, TitleSource};
use protocol::worker::TitleReply;
use protocol::worker::one_off::CheckTitle;
use test_hub::events::user_prompt;
use test_hub::{TestHub, WorkerAnswer};

use crate::support::{Ui, direct_source, one_chat, scripted_workspace};

fn rename(ui: &mut Ui, id: &str) {
    ui.right_click(SharedString::from(id.to_string()));
    ui.click_label("Rename…");
}

#[gpui_kit::test]
fn keeping_titles_up_to_date_changes_the_tab_on_the_next_turn_without_a_chat_message(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    let chat = ui.active_chat();
    let tab = format!("chat-{chat}");
    hub.on_worker_request(|call: &CheckTitle| {
        let title = if call.context.contains("\"first_prompt\"") {
            r#"{"chat":"Fix sign-in","goal":"Restore access","focus":null,"transition":"same"}"#
        } else if call.context.contains("Run tests") {
            r#"{"chat":null,"goal":"Restore access","focus":"Expiry tests","transition":"same"}"#
        } else {
            r#"{"chat":"Sign-in link expiry","goal":"Restore access","focus":"Email delay","transition":"same"}"#
        };
        Some(WorkerAnswer::Now(Ok(TitleReply { title: title.into() })))
    });
    ui.paste_text("say:Checking the sign-in issue");
    ui.press("enter");
    ui.wait_idle_with("the first reply", |text| text.contains("Checking the sign-in issue"));
    ui.wait("the opening title", |ui| ui.shows_label(&tab, "Fix sign-in"));
    ui.press("secondary-shift-d");
    let opening = open_title_check(&mut ui, "Chat title changed");
    let shown = ui.texts_shown();
    assert!(shown.contains("First prompt") && shown.contains("Restore access"), "{shown}");
    assert!(!shown.contains("Prior summary"), "{shown}");
    ui.press("secondary-shift-d");

    crate::settings::open_settings(&mut ui);
    ui.click("settings-page-hub-general");
    ui.wait("the automatic title options", |ui| ui.on("keep-up-to-date"));
    let calls = hub.asked().count("HubSwitches.set");
    ui.click("keep-up-to-date");
    ui.wait("the title setting to save", |ui| hub.asked().count("HubSwitches.set") > calls && ui.on("first-prompt"));
    ui.click("settings-back");
    ui.wait("the chat", |ui| ui.transcript().is_some());
    ui.click("composer");
    ui.paste_text("say:Links expire before the email arrives");
    ui.press("enter");
    ui.wait_idle_with("the diagnosis", |text| text.contains("Links expire before the email arrives"));
    ui.wait("the more specific title in the tab", |ui| ui.shows_label(&tab, "Sign-in link expiry"));

    assert_eq!(ui.active_chat(), chat);
    assert!(!ui.assistant_text().contains("Restore access"));
    let replies = ui.events().into_iter().filter(|e| matches!(e.body, EventBody::TurnEnded { .. }));
    assert_eq!(replies.count(), 2);
    assert!(!ui.texts_shown().contains("Chat title changed"));

    ui.press("secondary-shift-d");
    let first = open_title_check(&mut ui, "Chat title changed");
    let shown = ui.texts_shown();
    assert!(shown.contains("Email delay"), "{shown}");
    assert!(shown.contains("Prior summary") && shown.contains(&format!("Event {opening}")), "{shown}");
    ui.click(SharedString::from(format!("diagnostic-{first}")));

    ui.click("composer");
    ui.paste_text("say:Run tests");
    ui.press("enter");
    ui.wait_idle_with("the next reply", |text| text.contains("Run tests"));
    let next = open_title_check(&mut ui, "Chat title kept");
    let shown = ui.texts_shown();
    assert!(shown.contains("Expiry tests") && shown.contains("Restore access"), "{shown}");
    assert!(shown.contains("Prior summary") && shown.contains(&format!("Event {first}")), "{shown}");
    ui.click(SharedString::from(format!("copy-diagnostic-{next}")));
    let copied = ui.cx.read_from_clipboard().unwrap().text().unwrap();
    let details: serde_json::Value = serde_json::from_str(&copied).unwrap();
    assert_eq!(details["data"]["prior_summary_seq"], first.get());
    assert!(!copied.contains("Restore access") && !copied.contains("Sign-in link expiry"));
}

fn open_title_check(ui: &mut Ui<'_>, outcome: &str) -> Seq {
    ui.wait(outcome, |ui| ui.texts_shown().contains(outcome));
    let seq = ui.events().iter().rfind(|e| matches!(e.body, EventBody::ChatTitleChecked(_))).unwrap().seq;
    assert!(!ui.has(SharedString::from(format!("copy-diagnostic-{seq}"))));
    ui.click(SharedString::from(format!("diagnostic-{seq}")));
    ui.keep_to_the_end();
    ui.wait_for_the_chat_to_settle();
    seq
}

#[gpui_kit::test]
fn the_first_prompt_titles_the_workspace_and_a_rename_replaces_it(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let asked = hub.asked();
    let workspace = hub.workspaces()[0].id.clone();
    let name = hub.workspaces()[0].name.clone();
    let (_dir, source) = direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source.with_direct(hub.connector_with_seven()));
    ui.wait("the chat", |ui| ui.transcript().is_some());
    let row = format!("workspace-{workspace}");
    assert!(ui.shows_label(&row, &name), "the name, until there's a prompt");

    hub.update_workspace(&workspace, |w| w.title = Title::tidied("say:fix the login"));
    ui.wait("the title", |ui| ui.shows_label(&row, "say:fix the login"));

    let held = hub.wire().held_workspaces.clone();
    held.hold();
    rename(&mut ui, &row);
    assert!(ui.has_dialog());
    ui.input("Login bug");
    ui.press("enter");
    assert!(!ui.has_dialog());
    ui.wait("the committed workspace update to be held", |_| held.held() > 0);
    let renamed = hub.workspace_record(&workspace);
    assert_eq!(renamed.label(), "Login bug");
    let later = hub.update_session(&chat, |s| s.title = Title::tidied("Other change"));
    assert!(later.rev > renamed.rev);
    ui.wait("the later chat update", |ui| ui.shows_label(&format!("chat-{chat}"), "Other change"));
    assert!(ui.view().hub().commands().finished().try_recv().is_ok(), "rRPC rename must not use the legacy counter");
    let drain = ui.view().hub().drain_commands().expect("Client 7 connection attaches a command drain");
    let mut finished = ui.cx.read(desktop::app_tasks).expect("app runtime installed").submit(drain);
    ui.wait("the rename to finish while the workspace notice is held", |_| finished.try_recv().is_ok());
    assert!(ui.shows_label(&row, "say:fix the login"));
    held.let_go();
    ui.wait("the new title", |ui| ui.shows_label(&row, "Login bug"));
    assert!(ui.shows_label("workspace-title", "Login bug"), "the header too");

    rename(&mut ui, &row);
    ui.input("Never mind");
    ui.press("escape");
    assert!(!ui.has_dialog());
    ui.wait_for_commands();
    assert_eq!(hub.workspace_record(&workspace).label(), "Login bug");
    assert_eq!(asked.count("Workspaces.rename"), 1);
}

#[gpui_kit::test]
fn a_chat_is_renamed_from_its_tab(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let asked = hub.asked();
    let (_dir, source) = direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source.with_direct(hub.connector_with_seven()));
    ui.wait("the chat", |ui| ui.transcript().is_some());
    let tab = format!("chat-{chat}");
    assert!(ui.shows_label(&tab, "Untitled"), "until it has a title");

    rename(&mut ui, &tab);
    ui.press("enter");
    assert!(ui.has_dialog(), "an empty title keeps the dialog open");
    ui.input("First try");
    ui.click(SharedString::from("rename-confirm"));

    assert!(!ui.has_dialog());
    ui.wait("the chat's new title", |ui| ui.shows_label(&tab, "First try"));

    assert_eq!(asked.count("Chats.rename"), 1);

    rename(&mut ui, &tab);
    ui.press("enter");
    assert!(!ui.has_dialog(), "Return alone keeps the title it has");
    ui.wait_for_commands();
    let saved = hub.session(&chat).unwrap();
    assert_eq!(saved.title.as_deref(), Some("First try"));
    assert_eq!(saved.title_source, TitleSource::ByHand);
}

/// The scripted hook titles only a prompt that carries its title, after `titled:`, and fails any other, as the CLI does
/// when it isn't logged in.
#[gpui_kit::test]
fn a_new_title_is_asked_for_from_the_header_and_the_rows_menu(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    hub.on_worker_request(|asked: &CheckTitle| {
        let title = asked.context.split_once("titled:").and_then(|(_, title)| title.lines().next());
        Some(WorkerAnswer::Now(match title {
            Some(title) => Ok(TitleReply { title: serde_json::json!({"workspace":title}).to_string() }),
            None => Err(ApiError::new(ErrorCode::Worker, "no title to give")),
        }))
    });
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
    ui.click_menu_item("Regenerate title");
    ui.wait("the new title", |ui| ui.shows_label(&row, "Fix and test the login"));
    assert!(ui.shows_label("workspace-title", "Fix and test the login"), "the header too");

    rename(&mut ui, &row);
    ui.input("Login bug");
    ui.press("enter");
    ui.wait("the typed title", |ui| ui.shows_label(&row, "Login bug"));
    ui.click(SharedString::from("regenerate-title"));
    ui.wait("the title again", |ui| ui.shows_label(&row, "Fix and test the login"));
    let stored = test_hub::active_workspaces(&client).into_iter().find(|w| w.id == workspace).unwrap();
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
