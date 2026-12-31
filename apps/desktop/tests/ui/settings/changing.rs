#![cfg(test)]

use std::path::Path;

use gpui_kit::{AppContext as _, ElementId, TestAppContext, px, size};
use protocol::capability::output::ThinkingForm;
use protocol::client::chat_controls::ChatStatus;
use protocol::event::{ContentBlock, EventBody};
use protocol::model::{MessageId, WorkspaceStatus};
use protocol::tail::BlockKind;
use test_hub::events::{finished_turn, text, thought, user_prompt};
use test_hub::{TestHub, Turn};

use super::made_up::{in_a_workspace, thought_then_answered};
use crate::menus::{SETTINGS, choose};
use crate::support;
use crate::support::{Ui, labelled};

pub(super) fn settings_showing(ui: &mut Ui<'_>) -> bool {
    ui.has("settings-back") || ui.has("settings-all")
}

/// Opens Settings from the menus: the app menu on a Mac, and File elsewhere.
pub(crate) fn open_settings(ui: &mut Ui<'_>) {
    choose(ui, SETTINGS.0, SETTINGS.1);
    ui.wait("Settings", settings_showing);
}

fn flip_always_expand_thinking(ui: &mut Ui<'_>) {
    ui.click_label("Always expand thinking");
}

fn thinking_open(ui: &mut Ui<'_>) -> Vec<bool> {
    ui.labelled("Thinking").iter().map(|line| line.expanded().unwrap()).collect()
}

fn thinking_shown(ui: &mut Ui<'_>) -> Vec<ElementId> {
    ui.shown("thinking/")
}

fn click_thinking(ui: &mut Ui<'_>, position: usize) {
    ui.click_labelled("Thinking", position);
}

fn saved_as(settings_file: &Path, on: bool) -> bool {
    std::fs::read_to_string(settings_file)
        .is_ok_and(|saved| saved.contains(&format!(r#""always_expand_thinking": {on}"#)))
}

#[gpui_kit::test]
fn settings_shows_in_place_of_the_workspace_and_each_way_back_leaves_it_as_it_was(cx: &mut TestAppContext) {
    let (hub, mut ui) = in_a_workspace(cx);
    ui.input("half");
    assert!(ui.has("toggle-diff") && ui.has("sidebar-add"));
    assert!(ui.changes_open(), "the sidebar of changes starts open");
    let switcher = ui.bounds("hub-switcher");

    open_settings(&mut ui);
    assert!(!ui.has("toggle-diff"), "the workspace is hidden");
    assert!(!ui.has("sidebar-add"), "and so is the sidebar");
    assert_eq!(ui.bounds("hub-switcher"), switcher, "opening Settings keeps the hub switcher in place");
    ui.click("settings-back");
    assert!(!settings_showing(&mut ui), "the button goes back");
    assert!(ui.has("toggle-diff"));
    ui.input(" typed");
    assert_eq!(ui.composer_text(), "half typed", "focus is back where it was, after the button");

    ui.press("secondary-,");
    assert!(settings_showing(&mut ui), "Cmd-, opens it");
    ui.press("secondary-,");
    assert!(settings_showing(&mut ui), "Cmd-, again leaves it showing");
    ui.press("secondary-shift-b");
    ui.press("escape");
    assert!(!settings_showing(&mut ui), "Escape goes back");
    assert!(ui.changes_open(), "the sidebar of changes is still open, since its key did nothing in Settings");
    assert_eq!(ui.composer_text(), "half typed", "and Escape left the composer as it was");

    open_settings(&mut ui);
    ui.press("secondary-w");
    assert!(!settings_showing(&mut ui), "Cmd-W goes back");
    ui.wait_for_commands();
    assert_eq!(ui.open_chats().len(), 1, "Cmd-W leaves the chat open");
    assert_eq!(hub.asked().count("Chats.close"), 0, "and asked the hub to close nothing");
    assert_eq!(ui.view().latest_error(), None);
}

/// Its composer isn't drawn until Settings goes.
#[gpui_kit::test]
fn a_workspace_selected_behind_settings_has_the_keys_once_settings_goes(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let other = hub.workspace(&project, "ledger");
    hub.chat(&other, Turn::Idle, Vec::new());
    let showing = hub.workspace(&project, "points");
    hub.chat(&showing, Turn::Idle, Vec::new());
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the workspace", |ui| ui.view().selected() == Some(&showing) && ui.pane().is_some());
    open_settings(&mut ui);

    hub.update_workspace(&showing, |w| w.status = WorkspaceStatus::Archived);
    ui.wait("the other one, behind Settings", |ui| ui.view().selected() == Some(&other) && ui.pane().is_some());
    ui.press("escape");

    assert!(!settings_showing(&mut ui), "the keys still reach Settings");
    ui.wait_for_editable_draft();
    ui.input("here");
    assert_eq!(ui.composer_text(), "here", "and then the workspace showing");
}

#[gpui_kit::test]
fn always_expand_thinking_opens_thinking_and_is_saved(cx: &mut TestAppContext) {
    let (_hub, mut ui) = in_a_workspace(cx);
    let settings_file = ui.settings_file();
    assert_eq!(thinking_open(&mut ui), [false], "thinking starts as a line to open");
    assert!(thinking_shown(&mut ui).is_empty());

    open_settings(&mut ui);
    flip_always_expand_thinking(&mut ui);
    ui.click("settings-back");

    assert_eq!(thinking_open(&mut ui), [true]);
    assert_eq!(thinking_shown(&mut ui).len(), 1);
    ui.wait("the setting to be saved", |_| saved_as(&settings_file, true));
    open_settings(&mut ui);
    flip_always_expand_thinking(&mut ui);
    ui.click("settings-back");
    assert_eq!(thinking_open(&mut ui), [false], "turned off again");
}

#[gpui_kit::test]
fn a_setting_changed_just_before_quitting_is_saved(cx: &mut TestAppContext) {
    let (_hub, mut ui) = in_a_workspace(cx);
    let settings_file = ui.settings_file();
    open_settings(&mut ui);
    let id = ui.cx.update_window(ui.handle, |_, window, _| labelled(window, "Always expand thinking")).unwrap();

    // Straight after, with nothing let run in between.
    ui.cx.update_window(ui.handle, |_, window, cx| support::click(window, id, cx)).unwrap();
    ui.quit();

    let saved = std::fs::read_to_string(settings_file).unwrap();
    assert!(saved.contains(r#""always_expand_thinking": true"#), "{saved}");
}

#[gpui_kit::test]
fn thinking_closed_by_hand_stays_closed_while_new_thinking_opens(cx: &mut TestAppContext) {
    let hub = thought_then_answered();
    let following = hub.following();
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the answer", |ui| ui.assistant_text().contains("first answer"));
    open_settings(&mut ui);
    flip_always_expand_thinking(&mut ui);
    ui.click("settings-back");
    assert_eq!(thinking_open(&mut ui), [true]);

    click_thinking(&mut ui, 0);
    assert_eq!(thinking_open(&mut ui), [false]);
    let mut last = ui.events().last().cloned().unwrap();
    following.send_after(&mut last, user_prompt("Ponder again"));
    following.send_after(&mut last, thought("msg-3", "Weighing more levers"));
    following.send_after(&mut last, text("msg-4", "second answer"));
    following.send_after(&mut last, finished_turn(2, 0.01));
    ui.wait("the second answer", |ui| ui.assistant_text().contains("second answer"));

    assert_eq!(thinking_open(&mut ui), [false, true], "only the new thinking is open");
}

const HIGHLIGHT: &str = "Checking whether the evening express can reach the station on time";

fn stream_summary_and_highlights(hub: &TestHub) -> test_hub::AgentGate {
    let gate = hub.gate();
    let hold = gate.clone();
    hub.queue_turn(move |mut turn| {
        let hold = hold.clone();
        async move {
            let msg = MessageId::from(turn.next_id("msg"));
            let mut blocks = Vec::new();
            for (index, form, text) in [
                (0, ThinkingForm::Summary, "The signal is red."),
                (1, ThinkingForm::Highlights, "**Checking the signal**\n\nThe line is busy."),
                (2, ThinkingForm::Highlights, HIGHLIGHT),
                (3, ThinkingForm::Highlights, "**Checking the timetable**"),
            ] {
                turn.stream_block_start(&msg, index, BlockKind::Thinking, None);
                for chunk in text.split_inclusive(' ') {
                    turn.stream_thinking(&msg, index, Some(form), chunk);
                }
                blocks.push(ContentBlock::Thinking { text: text.into(), form: Some(form) });
            }
            assert!(turn.wait(&hold).await);
            turn.event(EventBody::Assistant {
                message_id: Some(msg),
                subagent: None,
                model: None,
                blocks,
                first_index: Some(0),
            });
        }
    });
    gate
}

#[gpui_kit::test]
fn a_saved_setting_expands_summaries_and_leaves_highlights_closed_until_opened(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let chat = hub.chat(&workspace, Turn::Idle, Vec::new());
    let (_dir, source) = support::direct_source(&hub);
    std::fs::write(source.paths.data_dir.join("settings.json"), r#"{"always_expand_thinking": true}"#).unwrap();
    let thought = stream_summary_and_highlights(&hub);
    let mut ui = Ui::open_on_source(cx, source);
    ui.wait("the chat", |ui| ui.transcript().is_some());
    ui.activate_chat(&chat);
    ui.cx.simulate_window_resize(ui.handle, size(px(1800.0), px(860.0)));
    ui.frame();
    ui.paste_text("think");

    ui.press("enter");
    ui.wait("thinking to stream", |ui| {
        ui.transcript().is_some_and(|t| ui.cx.read_entity(&t, |t, _| t.streaming_text().contains("timetable")))
    });

    assert_eq!(thinking_shown(&mut ui).len(), 1, "only the summary starts open");
    assert_eq!(thinking_open(&mut ui), [false], "only the multiline highlight can open");
    ui.cx.simulate_window_resize(ui.handle, size(px(420.0), px(860.0)));
    ui.frame();
    assert_eq!(thinking_open(&mut ui), [false, false], "the clipped highlight can now open too");
    assert_eq!(ui.labelled("Thinking, Checking the timetable")[0].expanded(), None);
    ui.click_label("Thinking, Checking the timetable");
    assert_eq!(thinking_shown(&mut ui).len(), 1, "a complete highlight has no action");
    click_thinking(&mut ui, 0);
    let streaming = thinking_shown(&mut ui);
    assert_eq!(streaming.len(), 2);
    thought.open();
    // The chat's record says it's idle on the hub's feed, apart from its events, so the recorded thinking is waited
    // for, with the end of its turn, rather than read as soon as the chat is idle.
    ui.wait("the thinking to finish, and its turn to be drawn to its end", |ui| {
        ui.chat_status() == Some(ChatStatus::Idle) && ui.turn_drawn_to_its_end()
    });
    assert_eq!(thinking_open(&mut ui), [true, true, false], "the click survives recording");
    assert_eq!(ui.labelled("Thinking, Checking the timetable")[0].expanded(), None);
    assert_eq!(thinking_shown(&mut ui), streaming, "the same text, recorded");
    click_thinking(&mut ui, 2);
    assert_eq!(thinking_open(&mut ui), [true, true, true]);
    ui.cx.simulate_window_resize(ui.handle, size(px(1800.0), px(860.0)));
    ui.frame();
    assert_eq!(thinking_open(&mut ui), [true, true, true], "widening the window leaves it open");
    click_thinking(&mut ui, 2);
    assert_eq!(thinking_open(&mut ui), [true, true], "the complete highlight has no action");

    click_thinking(&mut ui, 1);
    assert_eq!(thinking_open(&mut ui), [true, false]);
    crate::finding::find(&mut ui, "line is busy");
    ui.wait("Find to reveal text under the heading", |ui| thinking_open(ui) == [true, true]);
}

#[gpui_kit::test]
fn both_script_drafts_survive_reconnection_and_a_refused_save(cx: &mut TestAppContext) {
    let hub = TestHub::builder().build();
    let project = hub.project("roundhouse");
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.click(format!("settings-page-project-{project}"));
    ui.click("project-scripts");
    ui.wait("workspace scripts", |ui| ui.has("Setup script"));
    ui.click("Setup script");
    ui.input("make setup");
    ui.click("Archive script");
    ui.input("make clean");
    ui.wait("unsaved scripts", |ui| ui.on("save"));

    let reads = hub.asked().count("Machines.info");
    let held = hub.wire().held_list.clone();
    held.hold();
    crate::catching_up::connect_again(&mut ui);
    ui.wait("machine information while the project revision is pending", |ui| {
        held.held() > 0 && hub.asked().count("Machines.info") > reads && ui.has("Setup script") && ui.off("save")
    });
    held.let_go();
    ui.wait("both edits to be ready to save", |ui| ui.on("save"));

    let method = "Machines.save_workspace_scripts";
    let saving = hub.wire().hold_seven_requests(method);
    ui.click("save");
    ui.wait("the pending save", |ui| saving.held() == 1 && ui.off("save"));
    let renamed = hub.update_project(&project, |p| p.name = "renamed".into());
    saving.let_go();
    ui.wait("the stale revision", |ui| ui.has("script-save-error") && ui.on("save"));
    assert_eq!(hub.asked().count(method), 1);
    assert_eq!(hub.projects()[0].workspace_scripts, renamed.workspace_scripts);

    ui.wait("the new project revision", |ui| {
        ui.view().records().projects().iter().any(|p| p.id == project && p.rev == renamed.rev)
    });
    ui.click("save");
    ui.wait("both saved scripts", |ui| {
        ui.view().records().projects().iter().any(|p| {
            p.id == project
                && p.workspace_scripts.as_ref().is_some_and(|s| s.setup == "make setup" && s.archive == "make clean")
        })
    });
}
