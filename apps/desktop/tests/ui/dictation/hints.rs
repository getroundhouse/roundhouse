use dictation::fake::FakeEngine;
use gpui_kit::{AppContext as _, TestAppContext};
use protocol::fixtures::{approval_request, asking, question};
use protocol::model::{DecisionDraft, SessionStatus, SoFar};
use test_hub::TestHub;
use test_hub::events::{finished_turn, first_turn, text, user_prompt};

use super::support::{attach_agent, hearing, hold_option_space, let_go, ready_with, say};
use crate::support::Ui;

#[gpui_kit::test]
fn composer_dialog_and_question_answers_pass_their_surrounding_terms_as_hints(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let chat = hub.chat(
        &workspace,
        SessionStatus::Idle,
        first_turn(user_prompt("Check runtime"), [text("msg-1", "Check `Tokio` runtime"), finished_turn(1, 0.01)]),
    );
    let (worker, run) = attach_agent(&hub, &chat);
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the chat's reply", |ui| ui.assistant_text().contains("Tokio"));
    let engine = ready_with(&mut ui, FakeEngine::new(&["use", "sqlite", "in", "tokio"]));
    let repo_name = ui.view().records().projects()[0].name.clone();
    let ws_name = ui.view().records().workspaces().last().unwrap().name.clone();

    // 1. New-workspace dialog hints the repository's name, with neither SQLite nor Tokio in context yet.
    ui.open_new_workspace();
    ui.click("new-workspace-writing");
    hold_option_space(&mut ui);
    say(&mut ui, &engine, "use sqlite in tokio.");
    ui.wait("the dialog's live text", |ui| ui.has("dictation-live"));
    let_go(&mut ui);
    ui.wait("the dialog's dictated text", |ui| ui.dialog_text() == "Use sqlite in tokio.");
    assert!(engine.last_hints().words().iter().any(|h| h == &repo_name));
    ui.press("escape");
    ui.wait_out_the_dialog_going();

    // 2. Workspace composer hints the workspace, repository and identifiers from the chat (`Tokio`).
    ui.click("dictate");
    say(&mut ui, &engine, "use sqlite in tokio.");
    hearing(&mut ui, "use");
    ui.click(dictation_ui::STOP);
    ui.wait("composer text with Tokio hinted", |ui| ui.composer_text() == "Use sqlite in Tokio.");
    let composer_hints = engine.last_hints();
    assert!(composer_hints.words().iter().any(|h| h == &ws_name));
    assert!(composer_hints.words().iter().any(|h| h == "Tokio"));

    // 3. Question answer hints the question's options (`SQLite`, `Postgres`) alongside the chat and workspace.
    assert!(worker.emit_agent_event(
        chat.clone(),
        run,
        approval_request("ask-1", asking(vec![question("Database?", &["SQLite", "Postgres"], false)])).into(),
    ));
    ui.wait("the question", |ui| ui.has("question-other"));
    ui.click("question-other");
    hold_option_space(&mut ui);
    let transcript = ui.transcript().unwrap();
    say(&mut ui, &engine, "use sqlite in tokio.");
    ui.wait("the answer's live text", |ui| ui.has("dictation-live"));
    let_go(&mut ui);
    ui.wait("question answer with both SQLite and Tokio hinted", |ui| {
        ui.cx
            .read_entity(&transcript, |t, cx| t.question().and_then(|p| p.read(cx).so_far(cx)))
            .is_some_and(|draft| typed_first(&draft) == Some("Use SQLite in Tokio."))
    });
    assert!(engine.last_hints().words().iter().any(|h| h == "Postgres"));
}

fn typed_first(draft: &DecisionDraft) -> Option<&str> {
    let SoFar::Answers { answers } = &draft.so_far else { return None };
    answers.first().map(|answer| answer.typed.as_str())
}
