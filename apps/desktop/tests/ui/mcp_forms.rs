#![cfg(test)]

use gpui_kit::TestAppContext;
use protocol::capability::approvals::{Asks, Decision};
use protocol::capability::asking::{Field, FieldKind, Required, ServerAnswer, ServerWants};
use protocol::capability::setup::ServerState;
use protocol::event::EventBody;
use protocol::fixtures::events::text;
use protocol::fixtures::{approval_request, cancelled, decided, observed, tool_server};
use protocol::model::ApprovalId;
use serde_json::json;
use test_hub::Turn;

use crate::support::{one_chat, open_on_the_chat};
use crate::tool_servers::{named, said};

fn asked(id: &ApprovalId) -> EventBody {
    approval_request(id.as_str(), Asks::Server(client_transcript::report_request())).into()
}

fn editable(id: &str) -> EventBody {
    let mut form = client_transcript::report_request();
    let ServerWants::Form { fields } = &mut form.wants else { panic!() };
    fields.push(Field {
        key: "limit".into(),
        title: "Row limit".into(),
        description: None,
        required: Required::No,
        kind: FieldKind::Number { integer: true, default: None, minimum: None, maximum: None },
    });
    approval_request(id, Asks::Server(form)).into()
}

#[gpui_kit::test]
fn the_answer_menu_replies_to_the_visible_request(cx: &mut TestAppContext) {
    let mut events = vec![asked(&ApprovalId::from("first"))];
    events.extend((0..50).map(|i| text(&format!("m-{i}"), "Checking a different report.")));
    events.push(asked(&ApprovalId::from("second")));
    let (hub, chat) = one_chat(Turn::Working, events);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the second choice and a reminder", |ui| ui.visible("server-request") && ui.visible("choices"));
    ui.click("choices");
    ui.wait("the rest of the answers", |ui| ui.visible(("server-answer", 1usize)));
    let asked = hub.asked();
    assert_eq!(asked.count("ChatControls.answer_approval"), 0);
    ui.click(("server-answer", 1usize));
    ui.wait("the chosen answer", |_| asked.count("ChatControls.answer_approval") == 1);
    let call = asked.answered_approval().unwrap();
    assert_eq!(call.approval, ApprovalId::from("second"));
    let answer = ServerAnswer::Accept { values: [("format".to_string(), json!("csv"))].into() };
    assert_eq!(call.decision, Decision::Respond(answer));
}

#[gpui_kit::test]
fn review_keeps_the_answers_in_reach_on_a_tall_request(cx: &mut TestAppContext) {
    let mut form = client_transcript::report_request();
    form.message = "Item to include in the report.\n\n".repeat(60);
    let ServerWants::Form { fields } = &mut form.wants else { panic!() };
    fields[0].description = Some("Choose the format for every item in the report. ".repeat(3));
    let events = vec![
        approval_request("report", Asks::Server(form)).into(),
        text("later", &"Checking other items.\n\n".repeat(50)),
    ];
    let (hub, chat) = one_chat(Turn::Working, events);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("Review for the earlier request", |ui| ui.visible("server-request") && !ui.visible("answer"));
    ui.click("server-request");
    ui.wait("the pinned buttons", |ui| ui.visible("answer") && ui.visible("choices"));
    assert!(ui.bounds("transcript").contains(&ui.bounds("answer").center()));
    ui.click("answer");
    let asked = hub.asked();
    ui.wait("the first answer", |_| asked.count("ChatControls.answer_approval") == 1);
    let answer = ServerAnswer::Accept { values: [("format".to_string(), json!("pdf"))].into() };
    assert_eq!(asked.answered_approval().unwrap().decision, Decision::Respond(answer));
}

#[gpui_kit::test]
fn review_keeps_edits_and_submit_sends_the_choice_for_the_visible_form(cx: &mut TestAppContext) {
    let mut events = vec![editable("first")];
    events.extend((0..50).map(|i| text(&format!("m-{i}"), "Checking a different report.")));
    events.push(editable("second"));
    let (hub, chat) = one_chat(Turn::Working, events);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the second form and a reminder", |ui| ui.visible("server-request") && ui.visible("submit"));
    ui.input("Keep this draft.");
    assert!(ui.off("submit"));
    ui.click(("choice", 1usize));
    ui.wait("the second form ready to submit", |ui| !ui.off("submit"));
    let saved = hub.tool_servers().add(&named("Reports (team)", tool_server("reports")));
    hub.tool_servers().set_for_project(&hub.projects()[0].id, &[saved.id]);
    ui.wait("the saved name on both the card and Review", |ui| {
        ui.shows_label("card-title", "Reports (team) request")
            && ui.shows_label("review-summary", "1 more request, Reports (team) request")
    });
    assert!(!ui.off("submit"));
    ui.click("server-request");
    ui.wait("the first form without a choice", |ui| ui.visible("submit") && ui.off("submit"));
    ui.click("server-request");
    ui.wait("the second form with its choice", |ui| ui.visible("submit") && !ui.off("submit"));
    assert_eq!(ui.composer_text(), "Keep this draft.");

    let asked = hub.asked();
    assert_eq!(asked.count("ChatControls.answer_approval"), 0);
    ui.click("submit");
    ui.wait("the form submission", |_| asked.count("ChatControls.answer_approval") == 1);
    let call = asked.answered_approval().unwrap();
    assert_eq!(call.id, chat);
    assert_eq!(call.approval, ApprovalId::from("second"));
    let answer = ServerAnswer::Accept { values: [("format".to_string(), json!("csv"))].into() };
    assert_eq!(call.decision, Decision::Respond(answer));
}

#[gpui_kit::test]
fn submitted_values_are_visible_only_inside_the_open_history_row(cx: &mut TestAppContext) {
    let first = ApprovalId::from("first");
    let second = ApprovalId::from("second");
    let answer = ServerAnswer::Accept { values: [("format".to_string(), json!("csv"))].into() };
    let events = vec![
        asked(&first),
        decided(first.as_str(), Decision::Respond(answer)),
        asked(&second),
        cancelled(second.as_str()),
    ];
    let (hub, chat) = one_chat(Turn::Idle, events);
    hub.tool_servers().add(&named("Reports (team)", tool_server("reports")));
    let server = said("Reports_team", Some("reports"), ServerState::Connected);
    hub.observe(observed::tool_servers(chat.clone(), vec![server]));
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let row = "server-history/event/1/0";
    ui.wait("the two decisions", |ui| ui.visible(row) && ui.visible("server-history/event/3/0"));
    assert_eq!(ui.label(row).as_deref(), Some("Reports_team request, Submitted"));
    assert!(ui.texts_shown().contains("Expired"));
    assert!(!ui.texts_shown().contains("Spreadsheet"));
    ui.click(row);
    ui.wait("the field and submitted label", |ui| {
        let shown = ui.texts_shown();
        shown.contains("Format") && shown.contains("Spreadsheet")
    });
    assert!(!ui.visible("submit"));
    ui.click(row);
    ui.wait("the submitted answer folded away", |ui| !ui.texts_shown().contains("Spreadsheet"));
}
