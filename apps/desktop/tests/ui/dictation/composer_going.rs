use desktop::app::Linking;
use gpui_kit::{AppContext as _, TestAppContext};
use protocol::fixtures::{asking, question};
use protocol::model::WorkspaceStatus;
use test_hub::{NOW_MS, Turn};

use super::support::{
    ended, hearing, hold_option_space, live, on_the_keyboard, open_accepting, open_on_a_chat, press_space, ready, say,
};
use crate::support::{TestDaemon, Ui, id, one_chat, open_on_the_chat};

// A chat can already be in front while its draft is still loading and the microphone is absent.
fn click_dictate(ui: &mut Ui<'_>) {
    ui.wait("the Dictate button", |ui| ui.on("dictate"));
    ui.click("dictate");
}

#[gpui_kit::test]
fn opening_settings_ends_dictation_and_drops_what_was_not_final(cx: &mut TestAppContext) {
    let (_fake, mut ui) = open_on_a_chat(cx);
    let engine = ready(&mut ui);
    click_dictate(&mut ui);
    say(&mut ui, &engine, "fix the test");
    hearing(&mut ui, "fix");

    ui.press("secondary-,");
    ui.press("escape");

    assert_eq!(live(&mut ui), None);
    click_dictate(&mut ui);
    say(&mut ui, &engine, "in hub");
    ui.click(dictation_ui::STOP);
    ui.wait("only what's said since", |ui| ui.composer_text() == "In hub.");
}

#[gpui_kit::test]
fn another_chat_ends_dictation_and_nothing_goes_in_either(cx: &mut TestAppContext) {
    let (hub, mut ui, _) = open_accepting(cx, Turn::Idle);
    let first = ui.active_chat();
    let engine = ready(&mut ui);
    click_dictate(&mut ui);
    say(&mut ui, &engine, "fix the test");
    hearing(&mut ui, "fix");

    ui.pick_item("new-tab", "New chat");
    ui.wait("the new chat to show", |ui| ui.active_chat() != first);

    assert_eq!(live(&mut ui), None);
    click_dictate(&mut ui);
    say(&mut ui, &engine, "in hub");
    ui.click(dictation_ui::STOP);
    ui.wait("only what's said in this chat", |ui| ui.composer_text() == "In hub.");
    ui.wait_for_commands();
    assert_eq!(test_hub::composer_draft(&hub.connect("test").unwrap(), &first).draft.text, "");
    ui.show_chat(&first);
    assert_eq!(ui.composer_text(), "");
}

#[gpui_kit::test]
fn a_question_taking_the_composers_place_ends_dictation(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(Turn::Idle, Vec::new());
    let asked = hub.asked();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let engine = ready(&mut ui);
    click_dictate(&mut ui);
    say(&mut ui, &engine, "fix the test");
    hearing(&mut ui, "fix");

    crate::support::ask_in_chat(&hub, &chat, [asking(vec![question("Red or blue?", &["Red", "Blue"], false)])]);
    ui.wait("what it asks to show", |ui| ui.has(id("question")));
    ui.click(id("question-answer-0"));
    ui.click(id("question-send"));
    ui.wait("the answer to be sent", |_| asked.count("ChatControls.answer_approval") == 1);
    ui.wait_for_commands();
    ui.wait("the composer to come back", |ui| !ui.has(id("question")) && ui.has("dictate"));

    assert_eq!(live(&mut ui), None, "the composer comes back with nothing being dictated");
    assert_eq!(ui.composer_text(), "");
}

#[gpui_kit::test]
fn archiving_the_workspace_ends_dictation_and_another_can_be_dictated_to(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(Turn::Idle, Vec::new());
    let first = hub.workspaces()[0].id.clone();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let engine = ready(&mut ui);
    click_dictate(&mut ui);
    say(&mut ui, &engine, "fix the test");
    hearing(&mut ui, "fix");

    hub.update_workspace(&first, |w| {
        w.status = WorkspaceStatus::Archived;
        w.archived_at_ms = Some(NOW_MS + 1);
    });
    ui.wait("its pane to go", |ui| !ui.view().panes.contains_key(&first));

    let before = ui.view().records().workspaces().len();
    ui.open_new_workspace();
    ui.click("new-workspace-empty");
    ui.wait_for_a_new_workspace(before);
    click_dictate(&mut ui);
    say(&mut ui, &engine, "in hub");
    ui.click(dictation_ui::STOP);
    ui.wait("what's said in the next workspace", |ui| ui.composer_text() == "In hub.");
}

#[gpui_kit::test]
fn the_hub_restarting_leaves_it_dictating_as_it_leaves_whats_typed(cx: &mut TestAppContext) {
    let daemon = TestDaemon::new();
    let mut ui = Ui::open_with_a_repository(cx, &daemon);
    ui.new_workspace();
    let engine = ready(&mut ui);
    click_dictate(&mut ui);
    say(&mut ui, &engine, "fix the");
    hearing(&mut ui, "fix");

    let pid = daemon.client().hub_status().unwrap().pid;
    local_hub::stop_hub(daemon.runtime(), &daemon.hub.paths).unwrap();
    ui.wait_for_new_hub(&daemon, pid);

    assert!(live(&mut ui).is_some_and(|text| text.starts_with("fix")), "still dictating");
    say(&mut ui, &engine, "test");
    ui.click(dictation_ui::STOP);
    ui.wait("all of it, as one sentence", |ui| ui.composer_text() == "Fix the test.");
}

#[gpui_kit::test]
fn losing_the_hub_ends_it_since_the_composer_goes(cx: &mut TestAppContext) {
    let mut daemon = TestDaemon::new();
    test_hub::add_checkout(&daemon.client(), &daemon.repo());
    // So the app can't start another hub once this one has gone.
    let real = daemon.without_a_daemon();
    let mut ui = Ui::open(cx, &daemon);
    ui.wait("the repository", |ui| ui.view().records().projects().len() == 1);
    ui.new_workspace();
    let engine = ready(&mut ui);
    click_dictate(&mut ui);
    say(&mut ui, &engine, "fix the test");
    hearing(&mut ui, "fix");
    let pane = ui.pane().unwrap();

    local_hub::stop_hub(daemon.runtime(), &daemon.hub.paths).unwrap();
    ui.wait("the app to find no hub", |ui| matches!(ui.view().linking(), Linking::Failed(_)));
    // Ended as the hub went, not as it comes back, so the microphone isn't on for as long as there's no hub.
    assert!(!ui.cx.read_entity(&pane, desktop::workspace_pane::WorkspacePane::dictating));
    local_hub::connect_or_start(daemon.runtime(), &daemon.hub.paths, &real, "test").unwrap();
    ui.click("try-hub-again");
    ui.wait("the hub to come back", |ui| matches!(ui.view().linking(), Linking::Ready));

    assert_eq!(live(&mut ui), None, "the composer comes back with nothing being dictated");
    assert_eq!(ui.composer_text(), "");
}

#[gpui_kit::test]
fn another_app_in_front_stops_dictating_as_letting_go_does_and_what_was_said_goes_in(cx: &mut TestAppContext) {
    let (_fake, mut ui) = open_on_a_chat(cx);
    ui.bring_to_front();
    let engine = ready(&mut ui);
    hold_option_space(&mut ui);
    say(&mut ui, &engine, "fix the test");
    hearing(&mut ui, "fix");

    ui.send_to_back();
    ui.wait("the final text", |ui| ui.composer_text() == "Fix the test.");
    assert!(ui.has("dictate"), "the microphone stays, so what's beside it doesn't move");
    ui.bring_to_front();
    press_space(&mut ui);
    assert_eq!(ui.composer_text(), "Fix the test. ", "Space types again once the app is back");

    // Started from the button, it stops too, even with Space down for the other app, as ⌘Space would be.
    click_dictate(&mut ui);
    say(&mut ui, &engine, "in hub");
    hearing(&mut ui, "in");
    on_the_keyboard(&mut ui, true);
    ui.send_to_back();
    ui.wait("the final text", |ui| ui.composer_text() == "Fix the test. In hub.");
    ended(&mut ui);
}
