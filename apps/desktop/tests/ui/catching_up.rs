//! Each opens on a fake hub that holds back its list of records on a new connection until the test lets it go.

#![cfg(test)]

use std::time::Duration;

use desktop::app::AppView;
use desktop::file_view::FileView;
use gpui_kit::{AppContext as _, TestAppContext};
use protocol::attachment::{Attachment, MediaType};
use protocol::capability::settings::ModelCatalog;
use protocol::event::EventBody;
use protocol::model::{AgentKind, AttachmentId, FileContents, NewWorkspaceDraft, WorktreeFiles};
use protocol::prompt::{Prompt, PromptFrom};
use test_hub::events::{finished_turn, first_turn, text, turn, user_prompt};
use test_hub::{SUBMIT, TestHub, Turn};

use crate::support::{Ui, direct_source, one_chat, open_on_the_chat};

/// Longer than the find bar waits for typing to pause.
const PAUSE: Duration = Duration::from_secs(1);

/// Has the app connect again, so a test can hold the new connection catching up.
pub(crate) fn connect_again(ui: &mut Ui<'_>) {
    let view = ui.view.clone();
    ui.cx.update(|cx| view.update(cx, AppView::connect));
}

/// Waits until the window has taken up the catching-up connection and any in-flight hub work has settled.
pub(crate) fn wait_until_catching_up(ui: &mut Ui<'_>) {
    ui.wait("the app to take up the catching-up connection", |ui| ui.view().is_catching_up());
    ui.wait_for_hub_work();
}

/// Nothing typed is sent meanwhile, since the hub's first list may be about to make it wrong.
#[gpui_kit::test]
fn the_composer_waits_until_a_new_connection_has_caught_up(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(Turn::Idle, first_turn(user_prompt("Hello."), [text("hi", "Hi.")]));
    let held = hub.wire().held_list.clone();
    let asked = hub.asked();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.paste_text("say:after");
    assert!(!ui.off("send"), "Send is on while the hub is here");
    held.hold();

    connect_again(&mut ui);
    crate::support::wait_until("the new connection's list to be held", || held.held() > 0);
    wait_until_catching_up(&mut ui);
    assert!(ui.off("send"), "Send stays off while the connection catches up");
    ui.press("enter");

    assert_eq!(ui.composer_text(), "say:after", "Enter left what's typed");
    held.let_go();
    ui.wait("Send to be on once it has caught up", |ui| !ui.off("send"));
    assert_eq!(asked.count(SUBMIT), 0, "nothing was sent");
}

#[gpui_kit::test]
fn what_a_chat_couldn_t_read_or_find_while_catching_up_is_asked_again_once_it_has(cx: &mut TestAppContext) {
    let shot = shot();
    let hub = TestHub::new();
    hub.attachments().add(shot.id.clone(), crate::attachments::png());
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    // Far more events than a chat loads to start with, so the whole chat is searched at the hub. What's found is beside
    // the picture, so the chat stays where the picture is drawn.
    let mut events = Vec::new();
    let said = Vec::from_fn(1000, |i| text(&format!("count-{i}"), &format!("message {i}")));
    turn(&mut events, user_prompt("Count."), said);
    let looked_at = EventBody::UserPrompt {
        client_msg_id: None,
        prompt: Prompt::carrying("Look.".to_string(), vec![shot.clone()]),
        from: PromptFrom::Person,
    };
    turn(&mut events, looked_at, [text("seen", "Seen."), finished_turn(3, 0.01)]);
    let second = hub.chat(&workspace, Turn::Idle, events);
    // Made last, so it's the chat the window opens on, and the other's picture isn't read before.
    let first = hub.chat(&workspace, Turn::Idle, first_turn(user_prompt("Hello."), [text("hi", "Hi.")]));
    let (held, asked) = (hub.wire().held_list.clone(), hub.asked());
    let mut ui = open_on_the_chat(cx, &hub, &first);
    held.hold();
    connect_again(&mut ui);
    crate::support::wait_until("the new connection's list to be held", || held.held() > 0);

    ui.show_chat(&second);
    let transcript = ui.transcript().unwrap();
    let unreadable = |ui: &mut Ui<'_>| ui.cx.read_entity(&transcript, |t, _| t.picture_unreadable(&shot.id));
    ui.wait("the picture, unreadable", unreadable);
    ui.cx.update_window(ui.handle, |_, window, cx| transcript.update(cx, |t, cx| t.open_find(window, cx))).unwrap();
    ui.input("Seen");
    ui.cx.executor().advance_clock(PAUSE);
    ui.wait("the search to fail", |ui| ui.view().latest_error().is_some_and(|e| e.starts_with("Tried to find")));
    let (read_then, found_then) = (asked.count("attachment_read"), asked.count("Transcripts.find"));
    held.let_go();

    ui.wait("the picture, read once it has caught up", |_| asked.count("attachment_read") > read_then);
    ui.wait("the search, asked again", |_| asked.count("Transcripts.find") > found_then);
    ui.wait("the picture, shown", |ui| !unreadable(ui));
}

fn shown_text(ui: &Ui<'_>) -> Option<String> {
    let viewer = ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.diff.as_ref().map(|d| d.viewer.clone())).unwrap();
    ui.cx.read_entity(&viewer, FileView::shown_text)
}

#[gpui_kit::test]
fn a_file_opened_while_catching_up_is_read_once_it_has(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    hub.chat(&workspace, Turn::Idle, Vec::new());
    hub.set_worktree(WorktreeFiles { paths: vec!["notes.txt".into()], folders: Vec::new(), truncated: false });
    hub.set_worktree_file("notes.txt", FileContents::Text { text: "read at last\n".into(), version: None });
    let (held, asked) = (hub.wire().held_list.clone(), hub.asked());
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the All files tab", |ui| ui.has("sidebar-tab-all-files"));
    ui.click("sidebar-tab-all-files");
    ui.wait("All files to list it", |ui| ui.has("all-file-notes.txt"));
    held.hold();
    connect_again(&mut ui);
    crate::support::wait_until("the new connection's list to be held", || held.held() > 0);

    ui.click("all-file-notes.txt");
    wait_until_catching_up(&mut ui);
    assert!(shown_text(&ui).is_none(), "nothing is read while the connection catches up");

    assert_eq!(asked.count("workspace_file_read"), 0, "nothing was asked");
    held.let_go();
    ui.wait("the file, once it has caught up", |ui| shown_text(ui).as_deref() == Some("read at last\n"));
}

fn shot() -> Attachment {
    Attachment { id: AttachmentId::from("shot-1"), name: "shot.png".into(), media_type: MediaType::Png, size_bytes: 3 }
}

#[gpui_kit::test]
fn a_draft_s_file_cut_off_as_the_connection_went_is_read_back_once_the_next_has_caught_up(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(Turn::Idle, first_turn(user_prompt("Hello."), [text("hi", "Hi.")]));
    let shot = shot();
    hub.attachments().add_to_chat(&chat, &shot, crate::attachments::png());
    hub.set_draft(
        &chat,
        protocol::model::DraftToKeep { files: vec![shot.id], ..protocol::model::DraftToKeep::new("look at this") },
    );
    let (held, asked) = (hub.wire().held_list.clone(), hub.asked());
    // The connection goes as the file's read is on its way, and the app connects again by itself, to a hub that holds
    // back its list.
    hub.wire().hangs_up_reading.arm();
    let (_dir, source) = direct_source(&hub);
    let mut ui = Ui::open_window(cx, source, None);
    ui.wait("the next connection's list to be held", |_| held.held() > 0);

    wait_until_catching_up(&mut ui);
    assert!(ui.attached().is_empty(), "nothing is read back while the connection catches up");
    held.let_go();

    ui.wait("the file, back in the composer", |ui| ui.attached() == ["shot.png"]);
    assert_eq!(asked.count("attachment_read"), 2, "read again once the next connection had caught up");
    assert_eq!(ui.composer_text(), "look at this");
}

#[gpui_kit::test]
fn a_dialog_s_file_cut_off_as_the_connection_went_is_read_back_once_the_next_has_caught_up(cx: &mut TestAppContext) {
    let (hub, _) = one_chat(Turn::Idle, Vec::new());
    let shot = shot();
    hub.attachments().add(shot.id.clone(), crate::attachments::png());
    let draft =
        NewWorkspaceDraft { project_id: Some(hub.projects()[0].id.clone()), files: vec![shot], ..Default::default() };
    hub.set_new_workspace_draft(&draft);
    let (held, asked) = (hub.wire().held_list.clone(), hub.asked());
    hub.wire().hangs_up_reading.arm();
    let mut ui = Ui::open_on(cx, &hub);

    ui.open_new_workspace();
    ui.wait("the next connection's list to be held", |_| held.held() > 0);
    wait_until_catching_up(&mut ui);
    assert!(ui.dialog_attached().is_empty(), "nothing is read back while the connection catches up");
    held.let_go();

    ui.wait("the file, back in the dialog", |ui| ui.dialog_attached() == ["shot.png"]);
    assert_eq!(asked.count("new_workspace_draft_file_read"), 2, "read again once the next connection had caught up");
}

/// After reconnecting, the shared catalog subscription automatically picks up updated models without manual retry.
#[gpui_kit::test]
fn the_catalog_watch_resubscribes_after_a_new_connection(cx: &mut TestAppContext) {
    let hub = TestHub::builder().agent_offers(crate::support::agent_offers()).build();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let chat = hub.chat(&workspace, Turn::Idle, Vec::new());
    let first = protocol::fixtures::offer(
        "orchard",
        "Orchard",
        &[protocol::capability::settings::Effort::Low],
        protocol::capability::settings::Effort::Low,
    );
    hub.offer_models(AgentKind::Codex, &ModelCatalog { offered: vec![first], default_model: None });
    hub.set_agent(&chat, |s| {
        s.selection.agent = AgentKind::Codex;
        s.selection.model = protocol::model::ModelName::named("orchard");
    });
    let held = hub.wire().held_list.clone();
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("initial model label", |ui| ui.texts_shown().contains("Orchard"));
    held.hold();

    connect_again(&mut ui);
    crate::support::wait_until("the new connection's list to be held", || held.held() > 0);
    let second = protocol::fixtures::offer(
        "orchard",
        "Meadow",
        &[protocol::capability::settings::Effort::Low],
        protocol::capability::settings::Effort::Low,
    );
    hub.offer_models(AgentKind::Codex, &ModelCatalog { offered: vec![second], default_model: None });
    held.let_go();

    ui.wait("updated model label after reconnect", |ui| ui.texts_shown().contains("Meadow"));
}

#[gpui_kit::test]
fn the_first_list_opens_the_workspace_without_showing_an_empty_sidebar(cx: &mut TestAppContext) {
    let (hub, _) = one_chat(Turn::Idle, Vec::new());
    let held = hub.wire().held_workspaces.clone();
    held.hold();
    let (_dir, source) = direct_source(&hub);
    let mut ui = Ui::open_window(cx, source, None);
    ui.wait("the first workspace list", |_| held.held() > 0);
    ui.wait("the other records", |ui| ui.view().hub().caught_up());

    ui.wait("the status to catch up", |ui| ui.shows_label("connection-stage", "Loading workspaces"));
    assert!(!ui.has("installed-version"));
    assert!(ui.has("hub-switcher"));
    assert!(!ui.has("toggle-sidebar"));
    assert!(!ui.has("sidebar-add"));
    ui.cx.executor().advance_clock(Duration::from_secs(30));
    assert!(ui.has("connection-stage"), "a hub already sending its list can finish");
    assert!(!ui.has("try-hub-again"));

    held.let_go();
    ui.wait("the chat", |ui| ui.has(look::Region::Composer.id()));
    assert!(!ui.has("connection-stage"));
    assert!(ui.has("sidebar-add"));
    assert!(ui.has("toggle-sidebar"));
}

#[gpui_kit::test]
fn the_first_workspace_list_can_be_retried_if_the_hub_refuses_it(cx: &mut TestAppContext) {
    let (hub, _) = one_chat(Turn::Idle, Vec::new());
    hub.wire().omit_next_seven("Workspaces.list");
    let (_dir, source) = direct_source(&hub);
    let mut ui = Ui::open_window(cx, source, None);
    ui.wait("the list failure", |ui| ui.has("try-hub-again"));
    assert!(!ui.has("sidebar-add"));
    ui.click("try-hub-again");
    ui.wait("the chat", |ui| ui.has(look::Region::Composer.id()));
    assert!(!ui.has("try-hub-again"));
    assert!(!ui.label("hub-switcher").unwrap().contains("Refresh failed"));
}

#[gpui_kit::test]
fn a_hidden_read_warns_only_after_opening_that_workspace(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let first = hub.workspace(&project, "ledger");
    let second = hub.workspace(&project, "balances");
    let mut ui = Ui::open_on(cx, &hub);
    let shown = ui.view().selected().cloned().unwrap();
    let other = if shown == first { second } else { first };
    ui.wait("the visible pane", |ui| {
        let view = ui.view();
        view.records().workspace_detail(&shown).is_some() && view.records().terminals_loaded(&shown)
    });

    let feed = ui.view().feed().unwrap();
    hub.wire().omit_next_seven("Workspaces.detail");
    hub.wire().omit_next_seven("Workspaces.terminals");
    let detail = feed.follow_workspace(&other);
    let _shells = feed.follow_terminals(&other);
    ui.wait("both hidden failures", |ui| {
        let view = ui.view();
        view.records().workspace_detail_error(&other).is_some() && view.records().terminals_error(&other).is_some()
    });
    let warned = |ui: &mut Ui| ui.label("hub-switcher").unwrap().contains("Refresh failed");
    assert!(!warned(&mut ui));

    drop(detail);
    ui.wait("only the hidden terminal failure", |ui| ui.view().records().workspace_detail_error(&other).is_none());
    assert!(!warned(&mut ui));
    ui.click(crate::support::sidebar_row(&other));
    ui.wait("the warning for this pane", warned);
    ui.click("home");
    ui.wait("Home", |ui| ui.has("home-page"));
    assert!(!warned(&mut ui));
    ui.click(crate::support::sidebar_row(&other));
    ui.wait("the warning on return", warned);
    ui.click("hub-switcher");
    ui.click_menu_item("Try again now");
    ui.wait("both reads to resume", |ui| {
        let view = ui.view();
        view.records().workspace_detail(&other).is_some() && view.records().terminals_loaded(&other)
    });
    assert!(!warned(&mut ui));
}

#[gpui_kit::test]
fn a_workspace_whose_detail_fails_keeps_no_space_for_its_changes(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(Turn::Idle, Vec::new());
    let id = hub.workspaces()[0].id.clone();
    hub.wire().omit_next_seven("Workspaces.detail");
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the failure", |ui| ui.view().records().workspace_detail_error(&id).is_some());
    assert!(!ui.has("right-sidebar-edge"));
}

#[gpui_kit::test]
fn reconnecting_leaves_home_and_settings_where_they_were(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(Turn::Idle, Vec::new());
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let held = hub.wire().held_list.clone();
    ui.click("home");
    ui.wait("Home", |ui| ui.has("home-page"));
    ui.click("open-settings");
    ui.wait("Settings", |ui| ui.has("settings-back"));
    held.hold();
    connect_again(&mut ui);
    ui.wait("the next list", |_| held.held() > 0);
    assert!(ui.has("settings-back"));
    assert!(!ui.has("connection-stage"));
    ui.press("escape");
    assert!(ui.has("home-page"));
    ui.click("toggle-sidebar");
    assert!(!ui.has("compact-hub"));
    ui.cx.executor().advance_clock(Duration::from_millis(900));
    ui.click("toggle-sidebar");
    ui.cx.executor().advance_clock(Duration::from_millis(100));
    ui.click("toggle-sidebar");
    assert!(ui.label("compact-hub").unwrap().ends_with(" · Reconnecting"));
    held.let_go();
    ui.wait("the hub to return", |ui| ui.view().is_connected());
    assert!(ui.has("home-page"));
    assert!(!ui.has("compact-hub"));
    assert!(!ui.has("hub-switcher"));
}

#[gpui_kit::test]
fn a_slow_first_connection_warns_once_and_opens_as_soon_as_the_hub_answers(cx: &mut TestAppContext) {
    let (hub, _) = one_chat(Turn::Idle, Vec::new());
    let (resume, blocked) = flume::bounded::<()>(1);
    let (_dir, source) = direct_source(&hub);
    let dial = hub.connector_with_seven();
    let mut ui = Ui::open_window(
        cx,
        source.with_direct(move |intro| {
            let _ = blocked.recv();
            dial(intro)
        }),
        None,
    );
    assert!(ui.shows_label("connection-stage", "Connecting"));
    ui.cx.executor().advance_clock(Duration::from_secs(29));
    assert!(!ui.has("try-hub-again"));
    ui.cx.executor().advance_clock(Duration::from_secs(1));
    assert!(ui.has("try-hub-again"));
    assert!(!ui.has("toggle-sidebar"));
    ui.click("try-hub-again");
    assert!(ui.has("try-hub-again"));
    drop(resume);
    ui.wait("the workspace", |ui| ui.has(look::Region::Composer.id()));
    assert!(!ui.has("try-hub-again"));
}

#[gpui_kit::test]
fn a_service_that_needs_an_administrator_keeps_the_command_in_the_hub_menu(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(Turn::Idle, Vec::new());
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let manager = local_hub::service::Manager::Systemd;
    let view = ui.view.clone();
    ui.cx.update_entity(&view, |app, cx| app.show_stopped(desktop::app::StoppedHub::Service(manager), cx));

    ui.click("hub-switcher");
    let labels = ui.texts_shown();
    assert!(labels.contains("Try again now"));
    assert!(!labels.contains("Start the hub"));
    ui.click_menu_item("Copy start command");
    assert_eq!(ui.cx.read_from_clipboard().and_then(|item| item.text()), Some(manager.start_command()));
    assert!(ui.has(look::Region::Composer.id()));
}
