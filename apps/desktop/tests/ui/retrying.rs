#![cfg(test)]

use gpui_kit::{AppContext as _, ElementId, ScrollDelta, TestAppContext, point, px};
use protocol::capability::turns::OwnTurn;
use protocol::client::{ApiError, ClientRequest, ErrorCode};
use protocol::event::{
    AgentTask, EndedTask, EventBody, FailureKind, RequestFailure, TaskKind, TaskOutcome, TurnOutcome,
};
use protocol::model::{Seq, SessionId, SessionStatus};
use test_hub::{AgentGate, AgentTurn, ScriptedAgents, TestHub};

use crate::support::{Ui, click, open_on_the_chat, scripted_workspace, under_the_middle_of};

const RATE_LIMIT_SAID: &str = "You've reached your usage limit. Manage it at https://example.com/usage, to continue.";

fn fail_rate_limit(turn: &mut AgentTurn) {
    fail(turn, FailureKind::Limit, RATE_LIMIT_SAID, Some(1_700_000_000_000));
}

fn fail(turn: &mut AgentTurn, kind: FailureKind, message: &str, resets_at_ms: Option<i64>) {
    let failure = RequestFailure { http_status: None, kind, message: message.into(), resets_at_ms };
    turn.event(EventBody::RequestFailed { subagent: None, failure, again: None, tries: Vec::new() });
    turn.end_with(EventBody::TurnEnded {
        outcome: TurnOutcome::Error,
        result: Some(message.into()),
        errors: Vec::new(),
        duration_ms: Some(1),
        cost_usd: Some(0.0),
        num_turns: Some(1),
        started_at_ms: None,
        models: Vec::new(),
        tokens: None,
        reroutes: Vec::new(),
        only_compacted: false,
        request_failed: true,
        reply: None,
    });
}

fn background_task(id: &str, name: &str) -> AgentTask {
    AgentTask { description: Some(format!("Wait for {name}")), ..AgentTask::new(id, TaskKind::Command) }
}

fn long_prose() -> String {
    let sentence =
        "Signal box keeps the ledger of every train that passes and lever frame holds route clear. ".repeat(5);
    std::iter::repeat_n(sentence, 20).collect::<Vec<_>>().join("\n\n")
}

fn spawn_failing_followups(agent: ScriptedAgents, chat: SessionId, followups: Vec<(AgentTask, AgentGate, AgentGate)>) {
    tokio::spawn(async move {
        let mut remaining: Vec<AgentTask> = followups.iter().map(|(task, _, _)| task.clone()).collect();
        for (task, start, answered) in followups {
            start.wait().await;
            remaining.retain(|other| other.id != task.id);
            let left = remaining.clone();
            let ended = EndedTask { task, outcome: TaskOutcome::Finished, wait: None };
            let done = AgentGate::new();
            let finished = done.clone();
            assert!(agent.own_turn(&chat, OwnTurn::TaskEnded { ended: vec![ended] }, move |mut turn| async move {
                turn.event(EventBody::AgentTasks { tasks: left, stopped: Vec::new() });
                assert!(turn.wait(&answered).await);
                fail_rate_limit(&mut turn);
                finished.open();
            }));
            done.wait().await;
        }
    });
}

fn retry(card: Seq) -> ElementId {
    ElementId::NamedInteger("retry".into(), card.get())
}

fn prompts(ui: &Ui) -> Vec<String> {
    let said = |body: &EventBody| match body {
        EventBody::UserPrompt { prompt, .. } => Some(prompt.text.clone()),
        _ => None,
    };
    ui.events().iter().filter_map(|e| said(&e.body)).collect()
}

#[gpui_kit::test]
fn retry_asks_the_agent_to_carry_on_once_and_goes_as_soon_as_its_pressed(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    hub.queue_turn(|mut turn| async move {
        fail_rate_limit(&mut turn);
    });
    ui.press("secondary-shift-d");
    ui.paste_text("fail:rate_limit");
    ui.press("enter");
    let failed =
        |ui: &Ui| ui.events().iter().find(|e| matches!(e.body, EventBody::RequestFailed { .. })).map(|e| e.seq);
    ui.wait("the failed request", |ui| failed(ui).is_some());
    let card = failed(&ui).unwrap();
    ui.wait("its Retry", |ui| ui.visible(retry(card)));
    let line = gpui_kit::SharedString::from(format!("diagnostic-{card}"));
    ui.wait("the live failure diagnostic", |ui| ui.visible(line.clone()));
    ui.click(line);
    let copy = gpui_kit::SharedString::from(format!("copy-diagnostic-{card}"));
    ui.click(copy);
    let details = ui.cx.read_from_clipboard().unwrap().text().unwrap();
    assert!(!details.contains("example.com/usage"));
    assert!(ui.visible(retry(card)));

    let chat = ui.active_chat();
    ui.choose_model("model-picker", "Sonnet");
    ui.wait("a different model for Retry", |ui| {
        ui.on("send") && hub.session(&chat).unwrap().composer_selection().model.as_str() == "sonnet"
    });
    assert_ne!(hub.session(&chat).unwrap().model.as_str(), "sonnet");
    let transcript = ui.transcript().unwrap();
    assert_eq!(ui.cx.read_entity(&transcript, |t, _| t.retry_offered_at()), Some(card));

    // Read as the click is handled, before anything from the hub can arrive, so it's the prompt on its way that does
    // it.
    let (offered, under) = ui
        .cx
        .update_window(ui.handle, |_, window, cx| {
            click(window, retry(card), cx);
            let offered = transcript.read(cx).retry_offered_at();
            // Only when it's still there, as a click that did nothing leaves it.
            (offered, offered.map(|_| under_the_middle_of(window, retry(card))))
        })
        .unwrap();

    assert_eq!(offered, None, "gone as soon as it's pressed, so it can't be pressed twice. Under the click: {under:?}");
    let ended = |ui: &Ui| ui.events().iter().filter(|e| matches!(e.body, EventBody::TurnEnded { .. })).count();
    ui.wait("the turn it started to end", |ui| ended(ui) == 2);
    assert_eq!(prompts(&ui), ["fail:rate_limit", "Continue"]);
    assert_eq!(hub.session(&chat).unwrap().model.as_str(), "sonnet");
    assert!(!ui.has(retry(card)), "the agent carried on past it");
}

fn refused(cx: &mut TestAppContext, kind: FailureKind) -> (TestHub, Ui<'_>, Seq) {
    let hub = TestHub::builder().scripted_agent().agents(agents::descriptions()).build();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let chat = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    // The same words, whether or not the service identified the unsupported input.
    hub.queue_turn(move |mut turn| async move {
        fail(&mut turn, kind, "One item in this conversation is unsupported.", None);
    });
    ui.paste_text("check the tests");
    ui.press("enter");
    let transcript = ui.transcript().unwrap();
    let offered = |ui: &Ui| ui.cx.read_entity(&transcript, |t, _| t.retry_offered_at());
    ui.wait("Retry", |ui| offered(ui).is_some_and(|seq| ui.visible(retry(seq))));
    let card = offered(&ui).unwrap();
    ui.paste_text("something for later");
    (hub, ui, card)
}

fn options(card: Seq) -> ElementId {
    ElementId::NamedInteger("retry-options".into(), card.get())
}

fn fresh(card: Seq) -> ElementId {
    ElementId::NamedInteger("fresh-context".into(), card.get())
}

#[gpui_kit::test]
fn the_arrow_only_opens_the_menu_and_choosing_fresh_retries_in_the_same_chat(cx: &mut TestAppContext) {
    let (hub, mut ui, card) = refused(cx, FailureKind::Refused);
    let chat = ui.active_chat();
    assert!(!ui.has(fresh(card)));
    assert!(!ui.has(ElementId::NamedInteger("retry-suggestion".into(), card.get())));
    let held = hub.wire().hold(|request| matches!(request, ClientRequest::SessionRetryFresh(_)));
    ui.click(options(card));
    assert_eq!(hub.asked().count("session_retry_fresh"), 0);
    ui.click_menu_item("Rebuild context and retry");
    ui.wait("the request on its way", |_| held.held() == 1);
    assert!(!ui.has(retry(card)) && !ui.has(options(card)));
    assert_eq!(prompts(&ui), ["check the tests"]);
    held.let_go();
    ui.wait("the next turn to end", |ui| {
        ui.events().iter().filter(|e| matches!(e.body, EventBody::TurnEnded { .. })).count() == 2
    });
    assert_eq!(ui.active_chat(), chat);
    assert_eq!(ui.composer_text(), "something for later");
    assert_eq!(hub.asked().count("session_retry_fresh"), 1);
    assert_eq!(ui.shown("failed-request").len(), 1);
    assert!(!ui.has(retry(card)) && !ui.has(fresh(card)) && !ui.has(options(card)));
    assert_eq!(ui.shown("restarted-fresh").len(), 1);
    assert_eq!(ui.shown("bubble/").len(), 1, "only the original prompt has a bubble");
}

#[gpui_kit::test]
fn the_direct_suggestion_for_unsupported_input_leaves_plain_retry_on_an_old_hub(cx: &mut TestAppContext) {
    let (hub, mut ui, card) = refused(cx, FailureKind::UnsupportedInput);
    assert!(ui.visible(options(card)));
    assert!(ui.visible(ElementId::NamedInteger("retry-suggestion".into(), card.get())));
    hub.wire().refuse(
        |request| matches!(request, ClientRequest::SessionRetryFresh(_)),
        ApiError::new(ErrorCode::Unsupported, "unknown"),
    );
    ui.click(fresh(card));
    ui.wait("the refusal", |ui| ui.view().latest_error().is_some() && ui.visible(retry(card)));
    assert!(!ui.has(fresh(card)) && !ui.has(options(card)));
    assert_eq!(prompts(&ui), ["check the tests"]);
    assert_eq!(ui.composer_text(), "something for later");
    assert_eq!(hub.agent().started_specs().len(), 1);
    assert_eq!(hub.asked().count("session_retry_fresh"), 1);
}

fn queue_failing_chain(hub: &test_hub::TestHub) -> [(AgentGate, AgentGate); 2] {
    let first = (hub.gate(), hub.gate());
    let second = (hub.gate(), hub.gate());
    let agent = hub.agent();
    let followups = vec![
        (background_task("task-1", "first"), first.0.clone(), first.1.clone()),
        (background_task("task-2", "second"), second.0.clone(), second.1.clone()),
    ];
    hub.queue_turn(move |mut turn| {
        let (agent, followups) = (agent.clone(), followups.clone());
        async move {
            let tasks: Vec<AgentTask> = followups.iter().map(|(task, _, _)| task.clone()).collect();
            turn.say(long_prose());
            turn.event(EventBody::AgentTasks { tasks, stopped: Vec::new() });
            fail_rate_limit(&mut turn);
            spawn_failing_followups(agent, turn.session_id.clone(), followups);
        }
    });
    [first, second]
}

#[gpui_kit::test]
fn failures_in_a_row_are_one_card_as_each_arrives(cx: &mut TestAppContext) {
    let (hub, mut ui) = scripted_workspace(cx);
    let [(first_start, first_answered), (second_start, second_answered)] = queue_failing_chain(&hub);
    ui.paste_text("work and fail");
    ui.press("enter");
    let failures = |ui: &Ui| ui.events().iter().filter(|e| matches!(e.body, EventBody::RequestFailed { .. })).count();
    ui.wait("the first failure's card", |ui| failures(ui) == 1 && ui.shown("failed-request").len() == 1);
    assert!(ui.shown("failed-try").is_empty(), "the work it was partway through is just above");
    let transcript = ui.transcript().unwrap();
    let measured = |ui: &Ui| ui.cx.read_entity(&transcript, |t, _| t.list().rows_to_measure() == 0);
    let newest = |ui: &Ui, own: fn(&EventBody) -> bool| ui.row_of(ui.events().iter().rfind(|e| own(&e.body)).unwrap());
    let failed = |body: &EventBody| matches!(body, EventBody::RequestFailed { .. });
    let picked_up = |body: &EventBody| matches!(body, EventBody::OwnTurn(_));

    for (times, start, answered) in [(2, first_start, first_answered), (3, second_start, second_answered)] {
        let card_before = newest(&ui, failed);
        start.open();
        ui.wait("the line of the turn it picked up in", |ui| ui.shown("ended-task").len() == 1);
        let line = newest(&ui, picked_up);
        ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.0), px(2_000.0))));
        ui.wait("it out of sight", |ui| ui.shown("ended-task").is_empty() && ui.shown("failed-request").is_empty());

        answered.open();

        // The log is followed apart from the frame, and the list has a row past the log's for the chat's end, so it has
        // one past the failure's row only once the transcript has taken the failure in, and marked what it changes.
        let taken = |ui: &Ui| {
            let row = newest(ui, failed);
            ui.cx.read_entity(&transcript, |t, _| t.list().row_count() > row + 1)
        };
        ui.wait("the failure, and every height", |ui| failures(ui) == times && taken(ui) && measured(ui));
        let heights = ui.cx.read_entity(&transcript, |t, _| [card_before, line].map(|row| t.list().row_height(row)));
        assert_eq!(heights, [Some(px(0.0)); 2], "what the card says takes no room where it was, out of sight");
        ui.keep_to_the_end();
        ui.wait("one card for them all", |ui| {
            ui.shown("failed-request").len() == 1 && ui.shown("failed-try").len() == times
        });
    }

    let newest_failure = ui.events().into_iter().rfind(|e| failed(&e.body)).unwrap();
    // Retry is offered once the chat's record says its turn failed, which comes on the hub's feed apart from the
    // events.
    ui.wait("Retry on the card, which is the newest's", |ui| ui.visible(retry(newest_failure.seq)));
    assert!(ui.shown("ended-task").is_empty(), "each turn's line is in the card");
}
