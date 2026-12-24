#![cfg(test)]

use std::path::Path;

use gpui_kit::{AppContext as _, ElementId, TestAppContext};
use protocol::client::switches::{HubSwitchesClient, SetOutcome, Switch};
use protocol::event::{ContentBlock, EventBody};
use protocol::model::{HubSettings, MessageId, SessionStatus, WorkspaceStatus};
use protocol::tail::BlockKind;
use test_hub::TestHub;
use test_hub::events::{finished_turn, text, thought, user_prompt};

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
    assert_eq!(hub.asked().count("session_close"), 0, "and asked the hub to close nothing");
    assert_eq!(ui.view().error, None);
}

/// Its composer isn't drawn until Settings goes.
#[gpui_kit::test]
fn a_workspace_selected_behind_settings_has_the_keys_once_settings_goes(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let other = hub.workspace(&project, "ledger");
    hub.chat(&other, SessionStatus::Idle, Vec::new());
    let showing = hub.workspace(&project, "points");
    hub.chat(&showing, SessionStatus::Idle, Vec::new());
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the workspace", |ui| ui.view().selected() == Some(&showing) && ui.pane().is_some());
    open_settings(&mut ui);

    hub.update_workspace(&showing, |w| w.status = WorkspaceStatus::Archived);
    ui.wait("the other one, behind Settings", |ui| ui.view().selected() == Some(&other) && ui.pane().is_some());
    ui.press("escape");

    assert!(!settings_showing(&mut ui), "the keys still reach Settings");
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

#[gpui_kit::test]
fn a_saved_setting_is_in_force_from_the_start_and_thinking_streams_in_full(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let chat = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let (_dir, source) = support::direct_source(&hub);
    std::fs::write(source.paths.data_dir.join("settings.json"), r#"{"always_expand_thinking": true}"#).unwrap();
    // Thinking that goes on until the test has seen it shown while it streams.
    let thought = hub.gate();
    let hold = thought.clone();
    hub.queue_turn(move |mut turn| {
        let hold = hold.clone();
        async move {
            let msg = MessageId::from(turn.next_id("msg"));
            turn.stream_block_start(&msg, 0, BlockKind::Thinking, None);
            let mut full = String::new();
            for i in 0..=3 {
                let chunk = format!("idea{i} ");
                turn.stream_thinking(&msg, 0, &chunk);
                full.push_str(&chunk);
            }
            assert!(turn.wait(&hold).await);
            turn.event(EventBody::Assistant {
                message_id: Some(msg),
                subagent: None,
                model: None,
                blocks: vec![ContentBlock::Thinking { text: full }],
                first_index: Some(0),
            });
        }
    });
    let mut ui = Ui::open_on_source(cx, source);
    ui.wait("the chat", |ui| ui.transcript().is_some());
    ui.activate_chat(&chat);
    ui.paste_text("think");

    ui.press("enter");
    ui.wait("thinking to stream", |ui| {
        ui.transcript().is_some_and(|t| ui.cx.read_entity(&t, |t, _| t.streaming_text().contains("idea3")))
    });

    let streaming = thinking_shown(&mut ui);
    assert_eq!(streaming.len(), 1);
    thought.open();
    // The chat's record says it's idle on the hub's feed, apart from its events, so the recorded thinking is waited
    // for, with the end of its turn, rather than read as soon as the chat is idle.
    ui.wait("the thinking to finish, and its turn to be drawn to its end", |ui| {
        ui.session_status() == Some(SessionStatus::Idle) && ui.turn_drawn_to_its_end()
    });
    assert_eq!(thinking_open(&mut ui), [true]);
    assert_eq!(thinking_shown(&mut ui), streaming, "the same text, recorded");
}

pub(super) const KEEP_AWAKE: &str = "Keep computer awake while agents are working";
const SKIP_SAFETY_CHECKS: &str = "Skip Claude’s safety checks";
const ALLOW_CODEX_APPS: &str = "Allow Codex apps";
const BROWSER: &str = "Let agents use a browser";
const UPDATE_AUTOMATICALLY: &str = "Update automatically";

fn switch(ui: &mut Ui<'_>, name: &str) -> (bool, bool) {
    let switch = &ui.labelled(name)[0];
    (switch.checked() == Some(true), switch.disabled() != Some(true))
}

fn keep_awake_switch(ui: &mut Ui<'_>) -> (bool, bool) {
    switch(ui, KEEP_AWAKE)
}

fn before_switches_arrive(ui: &mut Ui<'_>) {
    assert_eq!(keep_awake_switch(ui), (false, false));
    assert!(ui.labelled(BROWSER).is_empty() && ui.labelled(UPDATE_AUTOMATICALLY).is_empty());

    let view = ui.view();
    let masked = view.records().hub_settings().unwrap();
    assert!(masked.keep_awake);
    let hidden = [
        masked.browser_on,
        masked.auto_update,
        masked.computer_on,
        masked.codex_apps_on,
        masked.allow_asked_in_full_access,
    ];
    assert_eq!(hidden, [None; 5]);

    ui.click("settings-page-agents");
    ui.wait("the independent machine information", |ui| ui.has("local-installation"));
    assert!(!ui.has("preferences"));
}

fn flip_switch(ui: &mut Ui<'_>, hub: &TestHub, label: &str, changes: &[bool], read: fn(&HubSettings) -> Option<bool>) {
    assert_eq!(switch(ui, label), (!changes[0], true));
    for &expected in changes {
        ui.click_label(label);
        ui.wait(label, |_| read(&hub.hub_settings()) == Some(expected));
        ui.wait(label, |ui| switch(ui, label) == (expected, true));
    }
}

fn check_agent_switches(ui: &mut Ui<'_>, hub: &TestHub) {
    ui.click("settings-page-agents");
    ui.wait("Claude settings", |ui| ui.has("preferences"));
    ui.click("preferences");
    flip_switch(ui, hub, SKIP_SAFETY_CHECKS, &[true, false], |s| s.allow_asked_in_full_access);
    ui.click("all-logins");
    ui.click("codex");
    ui.wait("Codex settings", |ui| ui.has("preferences"));
    ui.click("preferences");
    flip_switch(ui, hub, ALLOW_CODEX_APPS, &[true, false], |s| s.codex_apps_on);
}

#[gpui_kit::test]
fn each_switch_for_the_hubs_own_settings_changes_it_and_shows_what_the_hub_says_whoever_chose_it(
    cx: &mut TestAppContext,
) {
    let hub = TestHub::builder().agents(agents::descriptions()).build_info(test_hub::HubBuild::as_service()).build();
    hub.update_hub_settings(|settings| settings.keep_awake = false);
    hub.wire().mask_switches();
    let (_dir, source) = support::direct_source(&hub);
    let gate = waiting::Gate::closed();
    let held = gate.clone();
    let connect = hub.connector_allowing(move |request| {
        let waiting = (request.method.name == "HubSwitches.current").then(|| held.clone());
        async move {
            if let Some(gate) = waiting {
                gate.opened().await;
            }
            true
        }
    });
    let mut ui = Ui::open_on_source(cx, source.with_direct(connect));
    open_settings(&mut ui);
    ui.click("settings-page-hub-general");
    before_switches_arrive(&mut ui);
    gate.open();
    ui.wait("Claude preferences after the switch read", |ui| ui.has("preferences"));
    ui.click("settings-page-hub-general");
    ui.wait("Keep awake to show what was chosen before the app opened", |ui| keep_awake_switch(ui) == (false, true));
    flip_switch(&mut ui, &hub, KEEP_AWAKE, &[true], |s| Some(s.keep_awake));
    let saved = std::fs::read_to_string(ui.settings_file()).unwrap_or_default();
    assert!(!saved.contains("keep_awake"), "it's the hub's to keep, not the app's: {saved}");
    flip_switch(&mut ui, &hub, KEEP_AWAKE, &[false], |s| Some(s.keep_awake));

    check_agent_switches(&mut ui, &hub);

    ui.click("settings-page-hub-general");
    assert_eq!(keep_awake_switch(&mut ui), (false, true));
    flip_switch(&mut ui, &hub, BROWSER, &[true], |s| s.browser_on);
    flip_switch(&mut ui, &hub, UPDATE_AUTOMATICALLY, &[false], |s| s.auto_update);
    hub.update_hub_settings(|settings| settings.keep_awake = true);
    ui.wait("Keep awake to show what another client chose", |ui| keep_awake_switch(ui) == (true, true));

    let other = test_hub::block_on(async {
        HubSwitchesClient::new(hub.hub().seven_for_test("other", tokio::runtime::Handle::current()))
    });
    let set = |on| assert_eq!(other.set(Switch::KeepAwake, on).enqueue().unwrap().wait(), Ok(SetOutcome::Applied));
    for (outcome, updates) in [(SetOutcome::Applied, &[false, true][..]), (SetOutcome::Unavailable, &[false][..])] {
        let calls = hub.asked().count("HubSwitches.set");
        let reply = hub.wire().hold_seven_replies("HubSwitches.set", outcome);
        ui.click_label(KEEP_AWAKE);
        ui.wait("the pending switch", |ui| reply.held() == 1 && keep_awake_switch(ui) == (true, false));
        for &on in updates {
            set(on);
            ui.wait("the newer switch value", |ui| keep_awake_switch(ui) == (on, false));
        }
        let (last, refused) = (*updates.last().unwrap(), outcome == SetOutcome::Unavailable);
        reply.let_go();
        ui.wait("the switch reply", |ui| {
            keep_awake_switch(ui) == (last, true) && ui.has(format!("refused-{KEEP_AWAKE}")) == refused
        });
        assert_eq!(hub.asked().count("HubSwitches.set"), calls + 1);
    }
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

#[gpui_kit::test]
fn a_hub_that_cant_run_a_browser_or_doesnt_update_itself_has_no_switch_for_either(cx: &mut TestAppContext) {
    let hub = TestHub::builder().runs_no_browser().build();
    let (_dir, source) = support::direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source.with_direct(hub.connector_with_seven()));
    open_settings(&mut ui);

    ui.click("settings-page-hub-general");
    ui.wait("the hub's settings to show", |ui| keep_awake_switch(ui) == (true, true));

    assert!(ui.labelled(BROWSER).is_empty(), "no switch for a hub that can't run a browser");
    assert!(ui.labelled(UPDATE_AUTOMATICALLY).is_empty(), "no switch for a hub that doesn't update itself");
}
