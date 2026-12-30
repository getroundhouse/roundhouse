//! Commands on a desktop that accepts requests from a hub.

#![cfg(test)]

use desktop::computer_access;
use gpui_kit::{ElementId, ScrollDelta, TestAppContext, point, px};
use process::testing::WholeEnvironment;
use protocol::capability::approvals::Asks;
use protocol::client::chat_controls::ChatStatus;
use protocol::computer::Asked;
use protocol::event::EventBody;
use protocol::mcp::Called;
use protocol::model::Seq;
use serde_json::json;
use test_hub::events::{mcp, mcp_said};
use test_hub::{TestHub, Turn};

use crate::hub_switching::save_hubs;
use crate::settings::open_settings;
use crate::support::{Ui, call_in_chat, direct_source, direct_source_as, scripted_workspace};

const RUN: &str = "run_on_computer";

/// A desktop with an empty home folder.
struct Desk {
    home: tempfile::TempDir,
}

impl Desk {
    fn new(cx: &mut TestAppContext) -> Self {
        let home = tempfile::tempdir().unwrap();
        let machine = WholeEnvironment::for_a_test(home.path()).given().with("SHELL", "/bin/sh");
        cx.update(|cx| {
            // Revoke must stay in reach even when the computer's name makes the text wrap.
            desktop::app::the_device_name_is("Ada’s Virtual Machine for Development", cx);
            computer_access::start(machine, home.path().to_owned(), cx);
        });
        Self { home }
    }

    fn has(&self, file: &str) -> bool {
        self.home.path().join(file).exists()
    }
}

/// Whether the switch `id` lets its hub ask.
fn allows(ui: &mut Ui<'_>, id: &str) -> bool {
    let label = ui.label(id.to_owned()).unwrap();
    ui.labelled(&label)[0].checked() == Some(true)
}

fn allow_the_hub(ui: &mut Ui<'_>) {
    open_settings(ui);
    ui.click("settings-page-computer-access");
    ui.click("allow-this-hub");
    ui.wait("the switch to be on", |ui| allows(ui, "allow-this-hub"));
    ui.press("escape");
    // Closing Settings can restore focus while the composer is still waiting for the draft.
    ui.wait_for_editable_draft();
}

/// Has the agent find the one computer there is and run `commands` on it, one after another.
fn run(hub: &TestHub, ui: &mut Ui<'_>, commands: &'static [&'static str]) {
    hub.queue_turn(move |mut turn| async move {
        let listed = call_in_chat(&turn, "list_computers", json!({})).await.unwrap();
        let computer = listed["computers"][0]["id"].clone();
        for command in commands {
            let input = json!({ "computer": computer, "command": command, "reason": "To check it works" });
            let _ = call_in_chat(&turn, RUN, input).await;
        }
        turn.say("done");
    });
    ui.click("composer");
    ui.paste_text("Run it here");
    ui.press("enter");
}

/// Waits for the card, which has the buttons for its request.
fn asked(ui: &mut Ui<'_>) -> Seq {
    let seq = ui.next_open_approval();
    ui.wait("the request's card", |ui| ui.visible(button("run", seq)));
    seq
}

fn command(ui: &Ui<'_>, seq: Seq) -> String {
    let event = ui.events().into_iter().find(|event| event.seq == seq).unwrap();
    let EventBody::ApprovalRequested { request, .. } = event.body else { panic!("expected an approval") };
    let Asks::Computer { request } = request.asks else { panic!("expected a computer request") };
    let Asked::Run { command, .. } = request.asked else { panic!("expected a command") };
    command
}

fn button(name: &'static str, seq: Seq) -> ElementId {
    ElementId::NamedInteger(name.into(), seq.get())
}

/// The newest step whose line starts so.
fn line_of(ui: &mut Ui<'_>, start: &str) -> Option<ElementId> {
    let mut lines = ui.shown("call/");
    lines.reverse();
    lines.into_iter().find(|id| ui.label(id.clone()).is_some_and(|line| line.starts_with(start)))
}

#[gpui_kit::test]
fn run_once_allows_only_the_command_shown(cx: &mut TestAppContext) {
    const COMMANDS: &[&str] = &["touch first; echo Xcode 26.1", "touch second"];
    let desk = Desk::new(cx);
    let (hub, mut ui) = scripted_workspace(cx);
    allow_the_hub(&mut ui);

    run(&hub, &mut ui, COMMANDS);
    let first = asked(&mut ui);
    assert_eq!(command(&ui, first), COMMANDS[0]);
    assert!(!desk.has("first"), "nothing runs before it's answered");
    ui.wait("the chat to need its person", |ui| ui.chat_status() == Some(ChatStatus::WaitingApproval));
    ui.click(button("run", first));
    let second = asked(&mut ui);
    assert_eq!(command(&ui, second), COMMANDS[1]);
    ui.click(button("deny", second));
    ui.wait_for_the_turn();

    assert!(desk.has("first") && !desk.has("second"));
    assert!(!ui.has(button("run", first)) && !ui.has(button("run", second)), "an answered request has no card");
    assert!(ui.has("call-denied"));
    assert!(line_of(&mut ui, "Ran on ").is_some());
}

#[gpui_kit::test]
fn a_chat_allowed_to_run_commands_isnt_asked_again_until_its_access_is_revoked(cx: &mut TestAppContext) {
    let desk = Desk::new(cx);
    let (hub, mut ui) = scripted_workspace(cx);
    allow_the_hub(&mut ui);

    run(&hub, &mut ui, &["touch first", "touch second"]);
    let first = asked(&mut ui);
    ui.click(button("allow-chat", first));
    ui.wait_for_the_turn();
    assert!(desk.has("first") && desk.has("second"));
    let ran = line_of(&mut ui, "Ran on ").unwrap();
    ui.click(ran);
    ui.wait("what the chat may do there", |ui| !ui.labelled("Revoke").is_empty());
    ui.click_labelled("Revoke", 0);
    ui.wait("it to be revoked", |ui| ui.labelled("Revoke").is_empty());

    run(&hub, &mut ui, &["touch third"]);
    let third = asked(&mut ui);
    ui.click(button("deny", third));
    ui.wait_for_the_turn();

    assert!(!desk.has("third"));
}

#[gpui_kit::test]
fn another_client_can_revoke_access_when_the_agent_cannot_confirm_the_result(
    cx: &mut TestAppContext,
    other: &mut TestAppContext,
) {
    let desk = Desk::new(cx);
    let (hub, mut receiver) = scripted_workspace(cx);
    allow_the_hub(&mut receiver);
    hub.queue_turn(|mut turn| async move {
        let listed = call_in_chat(&turn, "list_computers", json!({})).await.unwrap();
        let computer = &listed["computers"][0]["id"];
        let input = json!({ "computer": computer, "command": "touch first", "reason": "Check access" });
        let id = turn.next_id("toolu");
        turn.event(mcp(&turn.next_id("msg"), &id, "roundhouse", RUN, input.clone()));
        turn.call_tool_as(&id, RUN, input).await.unwrap();
        let unconfirmed = Called::error("unconfirmed", "A change may have succeeded.");
        turn.event(mcp_said(&id, &unconfirmed.text, unconfirmed.is_error));
        turn.say("done");
    });
    receiver.click("composer");
    receiver.paste_text("Run it here");
    receiver.press("enter");
    let first = asked(&mut receiver);
    receiver.click(button("allow-chat", first));
    receiver.wait_for_the_turn();
    assert!(desk.has("first"));

    let (_dir, source) = direct_source_as(&hub, "reviewer");
    let mut ui = Ui::open_on_source(other, source);
    ui.wait("the chat", |ui| ui.transcript().is_some());
    ui.activate_chat(&receiver.active_chat());
    ui.wait_for_the_turn();
    let ran = line_of(&mut ui, "Ran on ").expect("the hub saw it end");
    ui.click(ran);
    ui.wait("the saved permission", |ui| !ui.labelled("Revoke").is_empty());
    ui.click_labelled("Revoke", 0);
    ui.wait("access to be revoked", |ui| ui.labelled("Revoke").is_empty());

    run(&hub, &mut receiver, &["touch second"]);
    let second = asked(&mut receiver);
    receiver.click(button("deny", second));
    receiver.wait_for_the_turn();
    assert!(!desk.has("second"));
}

#[gpui_kit::test]
fn turning_off_access_for_a_hub_cancels_its_pending_request(cx: &mut TestAppContext) {
    let desk = Desk::new(cx);
    let (hub, mut ui) = scripted_workspace(cx);
    allow_the_hub(&mut ui);
    run(&hub, &mut ui, &["touch first"]);
    let first = asked(&mut ui);

    open_settings(&mut ui);
    ui.click("settings-page-computer-access");
    ui.click("allow-this-hub");
    ui.press("escape");
    ui.wait_for_the_turn();

    assert!(!ui.has(button("run", first)) && !desk.has("first"));
    assert!(line_of(&mut ui, "Run on ").is_some(), "its step says it didn't run");
}

/// How many computers the agent is told it can use.
fn listed(hub: &TestHub, ui: &mut Ui<'_>) -> usize {
    let (told, listed) = std::sync::mpsc::channel();
    hub.queue_turn(move |mut turn| {
        let told = told.clone();
        async move {
            let answer = call_in_chat(&turn, "list_computers", json!({})).await.unwrap();
            told.send(answer["computers"].as_array().unwrap().len()).unwrap();
            turn.say("done");
        }
    });
    ui.click("composer");
    ui.paste_text("Which computers can you use?");
    ui.press("enter");
    ui.wait_for_the_turn();
    listed.recv_timeout(waiting::LIMIT).unwrap()
}

#[gpui_kit::test]
fn letting_one_hub_use_this_computer_gives_no_other_hub_any_access(cx: &mut TestAppContext) {
    let _desk = Desk::new(cx);
    let hub = TestHub::scripted();
    let chat = hub.chat(&hub.workspace(&hub.project("signals"), "ledger"), Turn::Idle, Vec::new());
    let (_dir, source) = direct_source(&hub);
    save_hubs(&source.paths.data_dir, &["Studio"]);
    let mut ui = Ui::open_on_source(cx, source);
    let studio = format!("allow-{}", "01".repeat(32));
    open_settings(&mut ui);
    ui.click("settings-page-computer-access");
    assert!(!allows(&mut ui, "allow-this-hub") && !allows(&mut ui, &studio), "every hub starts off");

    ui.click(studio.clone());
    ui.wait("the other hub's switch to be on", |ui| allows(ui, &studio));
    assert!(!allows(&mut ui, "allow-this-hub"));
    ui.press("escape");
    ui.activate_chat(&chat);
    let before = listed(&hub, &mut ui);
    allow_the_hub(&mut ui);
    let after = listed(&hub, &mut ui);

    assert_eq!((before, after), (0, 1));
}

#[gpui_kit::test]
fn another_client_can_review_the_details_and_approve_the_command(cx: &mut TestAppContext, other: &mut TestAppContext) {
    let desk = Desk::new(cx);
    let (hub, mut receiver) = scripted_workspace(cx);
    allow_the_hub(&mut receiver);
    run(&hub, &mut receiver, &["touch approved"]);
    let seq = asked(&mut receiver);

    let (_dir, source) = direct_source_as(&hub, "reviewer");
    let mut ui = Ui::open_on_source(other, source);
    ui.wait("the chat", |ui| ui.transcript().is_some());
    ui.activate_chat(&receiver.active_chat());
    assert_eq!(asked(&mut ui), seq);
    let height =
        |ui: &mut Ui<'_>| ui.bounds(button("run", seq)).origin.y - ui.bounds(button("request-info", seq)).origin.y;
    let closed = height(&mut ui);

    ui.click(button("request-info", seq));

    ui.wait("the details", |ui| height(ui) > closed);
    ui.click(button("run", seq));
    receiver.wait_for_the_turn();

    assert!(desk.has("approved"));
    assert!(!receiver.has(button("run", seq)));
}

#[gpui_kit::test]
fn a_request_out_of_view_has_a_way_back_to_it(cx: &mut TestAppContext) {
    let _desk = Desk::new(cx);
    let (hub, mut ui) = scripted_workspace(cx);
    allow_the_hub(&mut ui);
    let long = "What came before.\n\n".repeat(200);
    hub.queue_turn(move |mut turn| {
        let long = long.clone();
        async move { drop(turn.say(&long)) }
    });
    ui.paste_text("Say a lot");
    ui.press("enter");
    ui.wait_for_the_turn();
    run(&hub, &mut ui, &["true"]);
    let seq = asked(&mut ui);
    assert!(!ui.has("computer-request"), "its card is in view");

    ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.0), px(4000.0))));
    ui.wait("the way back", |ui| ui.has("computer-request") && !ui.has(button("run", seq)));
    ui.click("computer-request");

    ui.wait("the card", |ui| ui.visible(button("run", seq)) && !ui.has("computer-request"));
    ui.click(button("run", seq));
    ui.wait_for_the_turn();
}
