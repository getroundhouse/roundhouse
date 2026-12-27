#![cfg(test)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::{AppContext as _, ClipboardItem, TestAppContext, point, px};
use protocol::capability::approvals::{Asks, Decision, Request};
use protocol::capability::calls::Call;
use protocol::capability::calls::call::{Command, Runs};
use protocol::capability::calls::output::Ended;
use protocol::event::{About, AgentRunState, EventBody, TaskOutcome};
use protocol::fixtures::{
    ApprovalRequest, allow_once, approval_request, command_output, deny, tool_server, typed_call, typed_command,
    typed_denied, typed_request, typed_result,
};
use protocol::model::{ApprovalId, SessionStatus, SubagentId, ToolServer, ToolServerName, ToolUseId};
use serde_json::json;
use test_hub::events::{command, first_turn, launched, subagent, user_prompt};
use test_hub::{AgentTurn, TestHub};

use crate::support::{Ui, id, one_chat, open_on_the_chat, scripted_workspace};

/// A removal the agent asks about even with full access, since what it removes is only known once it runs.
const REMOVAL: &str = r#"rm -rf "$(cat gone-path)""#;
const SAYS_ITS_FOR: &str = "Run a command the test asked for";
const UNCHECKED_REASON: &str = "Dangerous rm operation on statically-unresolvable target: command substitution output";

fn outcomes(ui: &Ui) -> Vec<Option<Decision>> {
    let outcome = |event: &protocol::event::SessionEvent| match &event.body {
        EventBody::ApprovalResolved { decision, .. } => Some(decision.as_deref().cloned()),
        _ => None,
    };
    ui.events().iter().filter_map(outcome).collect()
}

fn removal_request() -> Request {
    let removal = Command { description: Some(SAYS_ITS_FOR.to_string()), ..typed_command(REMOVAL) };
    Request {
        asks: Asks::Call { call: Call::Command(removal) },
        suggested: Vec::new(),
        always: false,
        why: Some(UNCHECKED_REASON.into()),
    }
}

fn finish_command_call(
    turn: &AgentTurn,
    call_id: &str,
    subagent: Option<SubagentId>,
    decision: Decision,
    removed: &AtomicBool,
) {
    let block = match decision {
        Decision::Deny { words, .. } => {
            let text = words.as_deref().unwrap_or("denied");
            typed_denied(call_id, text, words.as_deref())
        }
        Decision::Allow { .. } => {
            removed.store(true, Ordering::SeqCst);
            typed_result(call_id, command_output("", Some(0), Ended::Exited), false)
        }
        other => panic!("unexpected decision for command approval: {other:?}"),
    };
    turn.event(EventBody::AgentUser { subagent, blocks: vec![block] });
}

async fn run_asking_subagents(turn: &mut AgentTurn, removed: &AtomicBool) {
    let mut pending = Vec::new();
    for n in 1..=2 {
        let (agent_call, sub, call, approval) = (
            ToolUseId::from(format!("agent-{n}")),
            SubagentId::from(format!("sub-{n}")),
            format!("call-{n}"),
            ApprovalId::from(format!("approval-{n}")),
        );
        let desc = format!("Check {n}");
        turn.event(subagent(
            &turn.next_id("msg"),
            agent_call.as_str(),
            "general-purpose",
            &desc,
            &format!("{desc}."),
            Runs::Background,
        ));
        turn.event(launched(agent_call.as_str()));
        turn.event(EventBody::SubagentStarted {
            call: agent_call,
            subagent: Some(sub.clone()),
            kind: Some("general-purpose".into()),
            description: Some(desc.clone()),
            prompt: Some(format!("{desc}.")),
            in_background: true,
        });
        let cmd = Command { description: Some(SAYS_ITS_FOR.to_string()), ..typed_command(REMOVAL) };
        turn.event(EventBody::Assistant {
            message_id: Some(turn.next_id("msg").into()),
            subagent: Some(sub.clone()),
            model: None,
            blocks: vec![typed_call(&call, Call::Command(cmd))],
            first_index: None,
        });
        if n == 1 {
            turn.event(EventBody::AgentState { state: AgentRunState::RequiresAction });
        }
        turn.event(EventBody::ApprovalRequested {
            approval_id: approval.clone(),
            request: Box::new(removal_request()),
            about: About::Call(call.clone().into()),
            asked_by: Some(sub.clone()),
        });
        pending.push((approval, sub, call));
    }
    while !pending.is_empty() {
        let Some((answered, decision)) = turn.next_decision().await else { return };
        let pos = pending.iter().position(|(id, _, _)| *id == answered).unwrap();
        let (_, sub, call) = pending.remove(pos);
        finish_command_call(turn, &call, Some(sub.clone()), decision, removed);
        turn.event(EventBody::SubagentEnded {
            subagent: sub,
            outcome: TaskOutcome::Finished,
            report: Some("Done.".into()),
            context_tokens: None,
        });
    }
    turn.event(EventBody::AgentState { state: AgentRunState::Running });
}

#[gpui_kit::test]
fn a_tools_use_is_asked_in_the_composers_place_and_denied_in_the_persons_words(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    let removed = Arc::new(AtomicBool::new(false));
    let removed_in_turn = Arc::clone(&removed);
    hub.queue_turn(move |mut turn| {
        let removed_in_turn = Arc::clone(&removed_in_turn);
        async move {
            let call_id = "toolu-1";
            turn.event(command(&turn.next_id("msg"), call_id, REMOVAL, Some(SAYS_ITS_FOR)));
            if let Some(decision) =
                turn.ask_approval("approval-1".into(), Some(call_id.into()), None, removal_request()).await
            {
                finish_command_call(&turn, call_id, None, decision, &removed_in_turn);
            }
        }
    });

    ui.ask(&format!("tool:{REMOVAL}"));
    assert!(!ui.has(id("add")), "the composer is put away");
    assert!(ui.shows_label("question-given", REMOVAL), "the command, whole");
    assert!(ui.has(id("question-reason")) && !ui.has(id("question-skip")));
    assert!(ui.shows_label("question-text", SAYS_ITS_FOR), "what the agent said it's for");

    // With Allow chosen and nothing typed, Enter in the typing row sends nothing, since the row says it denies.
    ui.click(id("question-answer-0"));
    ui.click(id("question-other"));
    ui.press("enter");
    ui.frame();
    assert_eq!(ui.session_status(), Some(SessionStatus::WaitingApproval), "nothing was sent");
    assert!(!removed.load(Ordering::SeqCst) && outcomes(&ui).is_empty());

    // Nor does a sentence meant for the composer: a key that types something takes back the Allow its `1` chose, so
    // its Enter sends nothing.
    ui.let_what_is_asked_settle();
    for key in ["1", "x"] {
        ui.press(key);
    }
    ui.let_what_is_asked_settle();
    ui.press("enter");
    ui.view().drafts().flushed().recv().unwrap();
    assert_eq!(ui.session_status(), Some(SessionStatus::WaitingApproval), "nothing was sent");
    assert!(!removed.load(Ordering::SeqCst) && outcomes(&ui).is_empty());

    ui.click(id("question-other"));
    ui.input("Remove it by its full path");
    ui.press("enter");
    ui.wait("the person's words", |ui| ui.told_to_agent().contains("Remove it by its full path"));
    ui.wait_for_the_turn();
    assert_eq!(outcomes(&ui), [Some(deny(Some("Remove it by its full path")))]);
    assert!(!removed.load(Ordering::SeqCst), "denied, so nothing was removed");
    assert!(ui.has(id("add")), "the composer is back");
    let denied = "Denied: Remove it by its full path";
    ui.wait("the call to say so", |ui| ui.shows_label("call-denied", denied));
}

#[gpui_kit::test]
fn subagents_that_ask_at_once_are_asked_in_turn_with_who_asks_and_how_many_wait(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    let removed = Arc::new(AtomicBool::new(false));
    let removed_in_turn = Arc::clone(&removed);
    hub.queue_turn(move |mut turn| {
        let removed_in_turn = Arc::clone(&removed_in_turn);
        async move {
            run_asking_subagents(&mut turn, &removed_in_turn).await;
        }
    });

    ui.ask(&format!("agents-ask:2:{REMOVAL}"));
    ui.wait("who asks", |ui| ui.shows_label("question-header", "Command · Check 1"));
    ui.wait("the count of what waits", |ui| ui.shows_label("question-more-waiting", "1 more waiting"));

    ui.click(id("question-answer-1"));
    ui.click(id("question-send"));
    ui.wait("the second to be asked", |ui| ui.shows_label("question-header", "Command · Check 2"));
    assert!(!ui.has(id("question-more-waiting")));
    assert!(!removed.load(Ordering::SeqCst), "the first was denied");

    ui.click(id("question-answer-0"));
    ui.click(id("question-send"));
    // The chat's record says it's idle on the hub's feed, apart from its events, so the answers recorded are waited
    // for, with the end of their turn, rather than read as soon as the chat is idle.
    ui.wait("the removal, and its turn to be drawn to its end", |ui| {
        ui.session_status() == Some(SessionStatus::Idle) && removed.load(Ordering::SeqCst) && ui.turn_drawn_to_its_end()
    });
    assert_eq!(outcomes(&ui), [Some(deny(None)), Some(allow_once())]);
}

#[gpui_kit::test]
fn the_command_asked_about_can_be_selected_and_copied_while_the_typing_row_has_focus(cx: &mut TestAppContext) {
    let (_hub, mut ui) = asked_to_remove(cx);
    ui.click(id("question-other"));

    let given = ui.bounds(id("question-given"));
    let from = point(given.left() + px(14.0), given.center().y);
    let to = point(given.right() - px(14.0), given.center().y);
    ui.drag(from, to);
    ui.cx.write_to_clipboard(ClipboardItem::new_string(String::new()));
    ui.press("secondary-c");

    let copied = ui.cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some(REMOVAL));
}

#[gpui_kit::test]
fn a_request_to_use_a_servers_tool_names_it_as_the_person_does_and_follows_the_hubs_servers(cx: &mut TestAppContext) {
    let input = json!({ "title": "Signals should say why a train stopped" });
    let call = Call::Mcp { server: "GitHub_Northwind".into(), tool: "create_issue".into(), input };
    let events = first_turn(user_prompt("File it."), [typed_request("approval-1", "mcp-1", call)]);
    let (hub, chat) = one_chat(SessionStatus::WaitingApproval, events);
    let named = |id: &str, name: &str| ToolServer { name: ToolServerName::stored(name.into()), ..tool_server(id) };
    hub.tool_servers().add(&named("github", "GitHub (Northwind)"));
    let mut ui = open_on_the_chat(cx, &hub, &chat);

    let whole = "{\n  \"title\": \"Signals should say why a train stopped\"\n}";
    ui.wait("the request", |ui| ui.shows_label("question-given", whole));
    assert!(ui.shows_label("question-header", "Create issue · GitHub (Northwind)"));
    assert!(ui.shows_label("question-text", "Use this tool?"));

    let transcript = ui.transcript().unwrap();
    let panel = |ui: &Ui<'_>| ui.cx.read_entity(&transcript, |t, _| t.question().unwrap().entity_id());
    let before = panel(&ui);
    let project = hub.projects()[0].id.clone();
    let mut follow = |shown: &str| {
        let found = |ui: &mut Ui<'_>| format!("the header says {:?}", ui.labels_in("question-header"));
        ui.wait_saying(shown, |ui| ui.shows_label("question-header", shown), found);
    };
    hub.tool_servers().remove(&"github".into());
    let replacement = named("github-2", "GitHub, Northwind");
    hub.tool_servers().add(&replacement);
    hub.tool_servers().set_for_project(&project, std::slice::from_ref(&replacement.id));
    follow("Create issue · GitHub, Northwind");
    hub.tool_servers().remove(&"github-2".into());
    follow("Create issue · GitHub_Northwind");
    assert_eq!(panel(&ui), before);
}

fn asked_to_remove(cx: &mut TestAppContext) -> (TestHub, Ui<'_>) {
    let says_its_for = "Run a command the test asked for";
    let removal = Command { description: Some(says_its_for.to_string()), ..typed_command(REMOVAL) };
    let request = ApprovalRequest {
        about: About::Call("toolu-1".into()),
        ..approval_request("approval-1", Asks::Call { call: Call::Command(removal) })
    };
    let request =
        request.because("Dangerous rm operation on statically-unresolvable target: command substitution output");
    let events = first_turn(
        user_prompt(&format!("tool:{REMOVAL}")),
        [command("msg-1", "toolu-1", REMOVAL, Some(says_its_for)), request.into()],
    );
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    hub.chat(&workspace, SessionStatus::WaitingApproval, events);
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the request", |ui| ui.shows_label("question-given", REMOVAL));
    (hub, ui)
}
