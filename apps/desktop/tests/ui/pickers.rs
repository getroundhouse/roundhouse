#![cfg(test)]

use std::sync::Arc;

use gpui_kit::test::ElementSnapshot;
use gpui_kit::{AppContext as _, ElementId, SharedString, TestAppContext};
use parking_lot::Mutex;
use protocol::capability::approvals::{ApprovalMode, Asks, Decision, Request};
use protocol::capability::calls::Call;
use protocol::capability::settings::Effort;
use protocol::client::chat_controls::ChatStatus;
use protocol::event::{ChatEvent, EventBody};
use protocol::fixtures::{full_access, plan_mode};
use protocol::model::{ApprovalId, ModelName, Rev, Seq, ToolUseId};
use test_hub::events::{command, printed};
use test_hub::{TestHub, Turn};

use crate::support::{CLAUDE_STARTS_WITH, Ui, one_chat, open_on_the_chat, scripted_workspace};

const ADD: &str = "add";

fn planning(ui: &mut Ui<'_>) -> bool {
    !ui.labelled("Plan mode").is_empty()
}

fn script_tool_turns(hub: &TestHub) -> Arc<Mutex<Vec<String>>> {
    let ran = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&ran);
    hub.on_prompt(move |mut turn| {
        let recorded = Arc::clone(&recorded);
        async move {
            if let Some(cmd) = turn.text().strip_prefix("tool:").map(str::to_string) {
                let call_id = ToolUseId::from(turn.next_id("toolu"));
                let call = Call::Command(protocol::fixtures::typed_command(&cmd));
                turn.event(command(&turn.next_id("msg"), call_id.as_str(), &cmd, None));
                if turn.settings().mode != Some(full_access()) {
                    let req = Request { asks: Asks::Call { call }, suggested: Vec::new(), always: false, why: None };
                    let answer = turn
                        .ask_approval(ApprovalId::from(turn.next_id("req")), Some(call_id.clone()), None, req)
                        .await;
                    if !matches!(answer, Some(Decision::Allow { .. })) {
                        return;
                    }
                }
                recorded.lock().push(cmd);
                turn.event(printed(call_id.as_str(), ""));
            } else if let Some(text) = turn.text().strip_prefix("say:") {
                let model = turn.settings().model;
                let model = model.as_ref().map_or("", ModelName::as_str);
                turn.say(format!("{model}: {text}"));
            }
        }
    });
    ran
}

#[gpui_kit::test]
fn plan_mode_changes_at_once_and_the_model_changes_on_the_next_prompt(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    let ran = script_tool_turns(&hub);
    let chat = ui.active_chat();

    // Full access, so a call runs without asking.
    let before = ui.reply_seq();
    ui.paste_text("tool:echo one > one.txt");
    ui.press("enter");
    ui.wait_for_turn_after(before);
    assert_eq!(ran.lock().as_slice(), ["echo one > one.txt"]);
    assert!(!planning(&mut ui));

    ui.press("shift-tab");
    ui.wait("plan mode", |ui| ui.chat_mode() == Some(plan_mode()) && ui.on("send"));
    assert!(planning(&mut ui), "the composer shows it's planning");
    assert_eq!(ui.composer_text(), "", "Shift-Tab types nothing");
    let before = ui.reply_seq();
    ui.paste_text("tool:echo two > two.txt");
    ui.press("enter");
    ui.wait("the question", |ui| ui.chat_status() == Some(ChatStatus::WaitingApproval));
    ui.allow_tool_use();
    ui.wait_for_turn_after(before);
    assert_eq!(ran.lock().as_slice(), ["echo one > one.txt", "echo two > two.txt"]);

    ui.press("shift-tab");
    ui.wait("full access", |ui| ui.chat_mode() == Some(full_access()) && ui.on("send"));
    assert!(!planning(&mut ui));
    let previous = hub.controls(&chat).agent.selection.model;
    ui.choose_model("model-picker", "Sonnet");
    ui.wait("the model", |ui| {
        hub.controls(&chat).composer_selection().model == ModelName::named("sonnet") && ui.on("send")
    });
    assert_eq!(hub.controls(&chat).agent.selection.model, previous);
    ui.paste_text("say:on sonnet");
    ui.press("enter");
    ui.wait_idle_with("a turn on the new model", |text| text.ends_with("sonnet: on sonnet"));
    let started = ui.events().iter().filter(|e| matches!(e.body, EventBody::AgentStarted { .. })).count();
    assert_eq!(started, 1, "the running agent takes the whole selection");

    // A new chat keeps the model, but plan mode belongs to the task at hand.
    ui.press("shift-tab");
    ui.wait("plan mode again", |ui| ui.chat_mode() == Some(plan_mode()) && ui.on("send"));
    ui.new_chat();
    assert_eq!(ui.chat_mode(), Some(full_access()));
    assert!(!planning(&mut ui));
    let pane = ui.pane().unwrap();
    assert_eq!(
        ui.cx.read_entity(&pane, |p, _| p.chat().map(|s| s.controls.agent.selection.model.clone())),
        Some(ModelName::named("sonnet"))
    );
}

fn plan_item(ui: &mut Ui<'_>) -> ElementSnapshot {
    let menu = ElementId::Name("popup-menu".into());
    let found = ui.labelled("Plan mode").into_iter().find(|found| found.path().contains(&menu));
    found.expect("the menu has plan mode")
}

#[gpui_kit::test]
fn shift_tab_twice_at_once_leaves_plan_mode_off_and_the_add_menu_turns_it_on_and_off(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    hub.on_prompt(|mut turn| async move {
        turn.say(turn.text().strip_prefix("say:").unwrap_or(turn.text()).to_string());
    });
    let chat = ui.active_chat();
    ui.paste_text("say:ready");
    ui.press("enter");
    ui.wait_idle_with("the reply", |text| text == "ready");

    ui.press_at_once(&["shift-tab", "shift-tab"]);

    // Compare the two logs on timeout to see whether the hub recorded a different count or the transcript is behind.
    ui.wait_saying(
        "both presses of Shift-Tab answered",
        |ui| mode_changes(ui.events()).len() == 2,
        |ui| {
            let drawn = mode_changes(ui.events());
            let recorded = mode_changes(hub.events_from(&chat, Seq::FIRST));
            format!("mode changes in the transcript {drawn:?}, in the hub's log {recorded:?}")
        },
    );
    let modes: Vec<_> = mode_changes(ui.events()).into_iter().map(|(_, mode)| mode).collect();
    assert_eq!(modes, [plan_mode(), full_access()], "the second press of Shift-Tab undid the first");
    ui.wait("full access after Shift-Tab twice", |ui| ui.chat_mode() == Some(full_access()) && ui.on("send"));
    assert!(!planning(&mut ui), "Shift-Tab twice leaves plan mode off");

    // With nothing focused, so it's the menu that puts focus in the text field.
    ui.cx.update_window(ui.handle, |_, window, cx| window.blur(cx)).unwrap();
    ui.click(SharedString::from(ADD));
    assert_ne!(plan_item(&mut ui).checked(), Some(true), "the menu's plan mode is off");
    ui.click_menu_item("Plan mode");
    ui.wait("plan mode from the menu", |ui| ui.chat_mode() == Some(plan_mode()) && ui.on("send"));
    assert!(planning(&mut ui), "the composer shows it's planning, from the menu");
    ui.input("next");
    assert_eq!(ui.composer_text(), "next", "focus is where the prompt is typed, after the menu");

    ui.click(SharedString::from(ADD));
    assert_eq!(plan_item(&mut ui).checked(), Some(true), "the menu's plan mode is on");
    ui.click_menu_item("Plan mode");
    ui.wait("full access from the menu", |ui| ui.chat_mode() == Some(full_access()) && ui.on("send"));
    assert!(!planning(&mut ui), "the menu turned plan mode off");
}

fn mode_changes(events: Vec<ChatEvent>) -> Vec<(Seq, ApprovalMode)> {
    events
        .into_iter()
        .filter_map(|event| match event.body {
            EventBody::AgentMode { mode, .. } => Some((event.seq, mode)),
            _ => None,
        })
        .collect()
}

#[gpui_kit::test]
fn a_picked_effort_reaches_the_next_turn_and_the_next_chat(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    hub.on_prompt(|mut turn| async move {
        let effort = turn.settings().effort.and_then(|e| e.as_str().map(str::to_string)).unwrap_or_default();
        turn.say(format!("effort={effort}"));
    });
    let chat = ui.active_chat();
    ui.paste_text("effort");
    ui.press("enter");
    ui.wait_idle_with("the hub's default effort", |text| text.contains("effort=xhigh"));

    ui.click("model-picker");
    ui.click("picker-models");
    ui.click_label("Medium");
    ui.press("enter");
    ui.wait("the effort", |ui| hub.controls(&chat).composer_selection().effort == Effort::Medium && ui.on("send"));
    assert_eq!(hub.controls(&chat).agent.selection.effort, Effort::Xhigh);
    ui.paste_text("effort");
    ui.press("enter");
    ui.wait_idle_with("the running agent's new effort", |text| text.contains("effort=medium"));
    let started = ui.events().iter().filter(|e| matches!(e.body, EventBody::AgentStarted { .. })).count();
    assert_eq!(started, 1, "the running agent takes the whole selection");

    ui.new_chat();
    let pane = ui.pane().unwrap();
    assert_eq!(
        ui.cx.read_entity(&pane, |p, _| p.chat().map(|s| s.controls.agent.selection.effort.clone())),
        Some(Effort::Medium)
    );
}

#[gpui_kit::test]
fn enter_waits_for_the_model_and_plan_choices_before_sending_the_draft(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    let draft = "say:Review the tests";
    let try_sending = |ui: &mut Ui<'_>, pending: test_hub::HeldList| {
        ui.press("enter");
        ui.wait("the pending choice", |_| pending.held() == 1);
        assert!(ui.off("send"));
        assert_eq!(ui.composer_text(), draft);
        assert_eq!(hub.asked().count(test_hub::SUBMIT), 0);
        pending.let_go();
        ui.wait("Send with the new settings", |ui| ui.on("send"));
    };
    ui.input(draft);
    let model = hub.wire().hold_seven_requests("ChatControls.choose_model");
    ui.choose_model("model-picker", "Sonnet high");
    try_sending(&mut ui, model);
    let mode = hub.wire().hold_seven_requests("ChatControls.set_mode");
    ui.press("shift-tab");
    try_sending(&mut ui, mode);

    ui.press("enter");
    ui.wait_idle_with("the reply to the draft", |text| text.contains("Review the tests"));
    assert_eq!(hub.asked().count(test_hub::SUBMIT), 1);
    let agent = hub.controls(&ui.active_chat()).agent;
    assert_eq!(agent.selection.model, ModelName::named("sonnet"));
    assert_eq!(agent.selection.effort, Effort::High);
    assert_eq!(agent.mode, plan_mode());
}

#[gpui_kit::test]
fn a_choice_the_hub_refuses_is_shown_and_changes_nothing(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(Turn::Idle, Vec::new());
    hub.set_agent(&chat, |s| s.selection.model = CLAUDE_STARTS_WITH.0);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    hub.wire().respond_seven(
        "ChatControls.choose_model",
        Err::<Rev, _>(protocol::client::chats::ChatRefusal::Invalid("not a model".into())),
    );
    let pane = ui.pane().unwrap();
    ui.choose_model("model-picker", "Sonnet high");
    ui.wait("the refusal", |ui| ui.view().latest_error().is_some());
    let model = ui.cx.read_entity(&pane, |p, _| p.chat().map(|s| s.controls.composer_selection().model));
    assert_eq!(model, Some(CLAUDE_STARTS_WITH.0));
}

#[gpui_kit::test]
fn a_plan_can_be_approved_or_sent_back(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    hub.on_prompt(|mut turn| async move {
        let plan = turn.text().strip_prefix("plan:").unwrap_or(turn.text()).to_string();
        let request =
            Request { asks: protocol::fixtures::plan(&plan), suggested: Vec::new(), always: false, why: None };
        let id = ApprovalId::from(turn.next_id("req"));
        if matches!(turn.ask_approval(id, None, None, request).await, Some(Decision::ApprovePlan { .. })) {
            turn.event(EventBody::AgentMode { mode: full_access(), from: None });
        }
    });
    ui.press("shift-tab");
    ui.wait("plan mode", |ui| ui.chat_mode() == Some(plan_mode()) && ui.on("send"));

    ui.paste_text("plan:First attempt");
    ui.press("enter");
    ui.wait("the plan", |ui| ui.chat_status() == Some(ChatStatus::WaitingApproval));
    ui.keep_planning();
    ui.wait_for_the_turn();
    assert_eq!(ui.chat_mode(), Some(plan_mode()), "still planning");

    ui.paste_text("plan:Second attempt");
    ui.press("enter");
    ui.wait("the next plan", |ui| ui.chat_status() == Some(ChatStatus::WaitingApproval));
    ui.approve_plan();
    ui.wait("plan mode to end, by the agent's own report", |ui| {
        ui.chat_status() == Some(ChatStatus::Idle)
            && ui.chat_mode() == Some(full_access())
            && ui.turn_drawn_to_its_end()
    });
    assert!(!planning(&mut ui));
}

#[gpui_kit::test]
fn reconnecting_to_an_earlier_copy_releases_the_wait_for_a_model_revision(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    ui.input("say:after");
    ui.wait("the draft", |ui| ui.on("send"));
    let method = "ChatControls.choose_model";
    hub.wire().respond_seven(method, Ok::<_, protocol::client::chats::ChatRefusal>(Rev::new(1_000_000)));
    ui.choose_model("model-picker", "Sonnet high");
    ui.wait("the pending revision", |ui| hub.asked().count(method) == 1 && ui.off("send"));
    ui.wait_for_commands();
    assert!(ui.off("send"));

    let next = hub.connector_with_seven()(&"desktop".into()).unwrap();
    ui.view().hub().carry_on_to(&next);
    ui.redraw();
    ui.wait("Send on the new connection", |ui| ui.on("send"));
    assert_eq!(hub.asked().count(method), 1);
}
