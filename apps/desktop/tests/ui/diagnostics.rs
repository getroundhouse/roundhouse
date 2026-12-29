#![cfg(test)]

use gpui_kit::{AppContext as _, ScrollDelta, SharedString, TestAppContext, point, px};
use protocol::client::window::Filter;
use protocol::event::EventBody;
use protocol::event::diagnostic::{Report, Route};
use protocol::model::{Seq, SessionStatus};
use test_hub::TestHub;
use test_hub::events::{text, turn, user_prompt};

use crate::finding::{FRAME, find, settle_with_the_match_in_view};
use crate::support::{Ui, one_chat, open_on_the_chat};

const TOGGLE: &str = "secondary-shift-d";

fn requested() -> EventBody {
    let fact = Report::CredentialRequested { attempt: 2, route: Route::Hub, can_reuse: Some(true) };
    EventBody::Diagnostic { fact: Box::new(fact) }
}

fn says(ui: &Ui<'_>) -> Option<String> {
    ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.find_says())
}

fn toggle_to(ui: &mut Ui<'_>, filter: Filter) {
    let transcript = ui.transcript().unwrap();
    ui.press(TOGGLE);
    ui.wait("the selected rows", |ui| {
        ui.cx.read_entity(&transcript, |t, _| {
            t.window_ready() && t.log().window().is_some_and(|window| window.filter() == filter)
        })
    });
    ui.settle(FRAME);
}

#[gpui_kit::test]
fn a_workspace_check_names_its_own_agent_after_the_chat_switches(cx: &mut TestAppContext) {
    use protocol::capability::conversation::HistoryFormat;
    use protocol::capability::settings::{Effort, Speed};
    use protocol::event::titles::{Check, Outcome, WorkspaceTitleCheck};
    use protocol::model::{AgentKind, ModelName};
    use protocol::prompt::ModelSelection;

    let hub = test_hub::starts::with_reviewer();
    let workspace = hub.workspace(&hub.project("signals"), "ledger");
    let switch = EventBody::AgentChanged {
        from: AgentKind::Codex,
        to: AgentKind::Claude,
        from_name: "Earlier agent".into(),
        to_name: "Claude Code".into(),
        history: HistoryFormat::Messages,
    };
    let selection = ModelSelection {
        agent: AgentKind::Codex,
        model: ModelName::named("gpt-6-luna"),
        effort: Effort::Low,
        speed: Speed::Standard,
    };
    let check = EventBody::WorkspaceTitleChecked(Box::new(WorkspaceTitleCheck {
        check: Check { selection: Some(selection), outcome: Outcome::Changed, duration_ms: 920, reason: None },
        changed_titles: 2,
        chats: Some(3),
        summaries: Some(2),
    }));
    let chat = hub.chat(&workspace, SessionStatus::Idle, vec![switch, check]);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    assert!(!ui.has("diagnostic-2"));

    toggle_to(&mut ui, Filter::Diagnostics);
    assert!(ui.texts_shown().contains("Workspace title changed"));
    assert!(!ui.texts_shown().contains("GPT-6 Luna"));
    ui.click("diagnostic-2");
    ui.wait_for_the_chat_to_settle();
    let shown = ui.texts_shown();
    assert!(shown.contains("Codex") && shown.contains("GPT-6 Luna"), "{shown}");
    assert!(shown.contains("Changed titles") && shown.contains("Summaries"), "{shown}");
    ui.click("copy-diagnostic-2");
    let copied = ui.cx.read_from_clipboard().unwrap().text().unwrap();
    let details: serde_json::Value = serde_json::from_str(&copied).unwrap();
    assert_eq!(details["data"]["agent"], "codex");
    assert_eq!(details["data"]["chats"], 3);
    assert_eq!(details["data"]["summaries"], 2);
}

#[gpui_kit::test]
fn the_shortcut_shows_the_event_in_one_chat_and_leaves_find_alone(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let mut events = Vec::new();
    turn(&mut events, user_prompt("Private prompt"), [requested(), text("reply", "Private reply")]);
    let chat = hub.chat(&workspace, SessionStatus::Idle, events);
    let other = hub.chat(&workspace, SessionStatus::Idle, vec![requested()]);
    let events = hub.events_from(&chat, Seq::FIRST);
    let request = events.iter().find(|e| matches!(e.body, EventBody::Diagnostic { .. })).unwrap();
    let line = SharedString::from(format!("diagnostic-{}", request.seq));
    let copy = SharedString::from(format!("copy-diagnostic-{}", request.seq));
    let mut ui = open_on_the_chat(cx, &hub, &chat);

    assert!(!ui.has(line.clone()));
    find(&mut ui, "access requested");
    ui.wait("the ordinary transcript", |ui| says(ui).as_deref() == Some("No matches"));
    ui.press(TOGGLE);
    ui.wait("the diagnostic row", |ui| ui.has(line.clone()));
    assert_eq!(says(&ui).as_deref(), Some("No matches"));
    assert!(!ui.has(copy.clone()));
    ui.click(line.clone());
    ui.click(copy);
    let copied = ui.cx.read_from_clipboard().unwrap().text().unwrap();
    assert!(!copied.contains("Private"));
    let details: serde_json::Value = serde_json::from_str(&copied).unwrap();
    assert_eq!(details["chat"], format!("roundhouse://chat/{chat}"));
    assert_eq!(details["seq"], request.seq.get());
    assert_eq!(details["kind"], "credential_requested");
    assert_eq!(details["data"]["attempt"], 2);

    ui.click("hide-diagnostics");
    assert!(!ui.has(line));
    assert_eq!(says(&ui).as_deref(), Some("No matches"));
    ui.press("escape");
    ui.press(TOGGLE);
    assert!(ui.has("hide-diagnostics"));
    ui.click(SharedString::from(format!("chat-{other}")));
    ui.wait("the other chat", |ui| !ui.has("hide-diagnostics"));
}

#[gpui_kit::test]
fn find_counts_only_the_message_when_an_older_page_also_has_a_diagnostic_with_the_same_words(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let mut events = Vec::new();
    turn(&mut events, user_prompt("What happened?"), [requested(), text("reply", "Access requested")]);
    turn(&mut events, user_prompt("Count."), Vec::from_fn(700, |i| text(&format!("count-{i}"), "next")));
    let chat = hub.chat(&workspace, SessionStatus::Idle, events);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let transcript = ui.transcript().unwrap();
    assert!(ui.cx.read_entity(&transcript, |t, _| !t.log().covers(0)));

    ui.press(TOGGLE);
    find(&mut ui, "Access requested");
    ui.wait("the first page", |ui| {
        ui.cx.read_entity(&transcript, |t, _| {
            t.log().covers(0) && t.log().item_of(protocol::model::Seq::FIRST).is_some()
        })
    });
    settle_with_the_match_in_view(&mut ui);
    assert_eq!(says(&ui).as_deref(), Some("1 of 1"));
}

#[gpui_kit::test]
fn toggling_after_scrolling_away_from_a_match_keeps_the_same_message_at_the_top(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let mut events = Vec::new();
    let replies = Vec::from_fn(100, |i| text(&format!("count-{i}"), if i == 70 { "needle" } else { "next" }));
    turn(&mut events, user_prompt("Count."), replies);
    let chat = hub.chat(&workspace, SessionStatus::Idle, events);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let transcript = ui.transcript().unwrap();
    find(&mut ui, "needle");
    ui.wait("the match", |ui| says(ui).as_deref() == Some("1 of 1"));
    settle_with_the_match_in_view(&mut ui);
    ui.cx.update_entity(&transcript, |t, cx| {
        t.list().go_to_row(30);
        cx.notify();
    });
    ui.settle(FRAME);
    let top = |ui: &Ui<'_>| ui.cx.read_entity(&transcript, |t, _| t.list().top());
    let before = top(&ui);
    assert_eq!(before.row, 30);
    for filter in [Filter::Diagnostics, Filter::Conversation] {
        toggle_to(&mut ui, filter);
        assert_eq!(ui.has("hide-diagnostics"), filter == Filter::Diagnostics);
        assert_eq!(top(&ui), before);
        assert_eq!(says(&ui).as_deref(), Some("1 of 1"));
    }
}

#[gpui_kit::test]
fn turning_on_diagnostics_makes_an_earlier_hidden_stretch_scrollable(cx: &mut TestAppContext) {
    let mut events = vec![text("first", "First reply")];
    events.extend((0..1400).map(|_| requested()));
    events.extend((0..700).map(|i| text(&format!("reply-{i}"), "Later reply")));
    let (hub, chat) = one_chat(SessionStatus::Idle, events);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let transcript = ui.transcript().unwrap();

    // Visit the stretch while it's hidden, then leave it outside the loaded window.
    ui.cx.update_entity(&transcript, |t, cx| {
        t.list().go_to_row(0);
        cx.notify();
    });
    ui.wait_for_the_chat_to_settle();
    assert!(ui.cx.read_entity(&transcript, |t, _| t.log().row(700).is_some_and(|row| row.first().is_none())));
    ui.keep_to_the_end();
    ui.wait_for_the_chat_to_settle();
    assert!(ui.cx.read_entity(&transcript, |t, _| !t.log().covers(700)));

    toggle_to(&mut ui, Filter::Diagnostics);
    ui.wait_for_the_chat_to_settle();
    let halfway = ui.cx.read_entity(&transcript, |t, _| t.list().scrolled() / 2.0);
    ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.0), halfway)));
    ui.wait_for_the_chat_to_settle();
    assert!(ui.texts_shown().contains("Access requested"));
}
