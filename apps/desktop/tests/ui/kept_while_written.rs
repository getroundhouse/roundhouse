//! A comment being written on the diff, and what's chosen and typed in answer to a question, which the hub keeps until
//! they're saved or sent, so they're there when the app opens again, and in any other client.

#![cfg(test)]

use client_core::fake_hub::Asked;
use client_core::fake_hub::events::{command, first_turn, typed_call, user_prompt};
use gpui_kit::{AppContext as _, TestAppContext};
use protocol::capability::approvals::Asks;
use protocol::capability::asking::Question;
use protocol::capability::calls::Call;
use protocol::capability::calls::call::Command;
use protocol::fixtures::{ApprovalRequest, approval_request, asking, question, typed_command};
use protocol::model::{
    AnswerSoFar, ApprovalId, CommentDraft, DecisionDraft, DiffSide, Record, Rev, Session, SessionId, SessionStatus,
    SoFar, UseChoice, WorkspaceId,
};

use crate::support::{Diff, Stack, Ui, id, one_chat, open_on_the_chat};

/// The comment the hub keeps as being written on the workspace's diff.
fn kept_comment(stack: &Stack, id: &WorkspaceId) -> Option<CommentDraft> {
    let workspaces = stack.client().workspace_list(false).unwrap();
    workspaces.into_iter().find(|w| &w.id == id).and_then(|w| w.comment_draft)
}

/// What's in the box on the diff, as the hub would keep it.
fn writing(ui: &Ui<'_>, diff: &Diff) -> Option<CommentDraft> {
    ui.cx.read_entity(&diff.file, desktop::file_diff::FileDiff::writing)
}

/// Opens a changed file's diff in the workspace showing, `a.txt`.
fn open_a_diff(ui: &mut Ui<'_>) -> Diff {
    let workspace = ui.view().selected().cloned().unwrap();
    std::fs::write(ui.worktree(&workspace).join("a.txt"), "one\ntwo\n").unwrap();
    let diff = ui.open_changes();
    ui.open_diff_of(&diff, "a.txt");
    diff
}

/// What's chosen and typed in answer to the question showing.
fn so_far(ui: &Ui<'_>) -> Option<DecisionDraft> {
    let transcript = ui.transcript()?;
    ui.cx.read_entity(&transcript, |t, cx| t.question().and_then(|panel| panel.read(cx).so_far(cx)))
}

/// What's typed in answer to the first question, or in the words to deny a tool's use in.
fn typed_in_answer(draft: Option<&DecisionDraft>) -> Option<&str> {
    match &draft?.so_far {
        SoFar::Answers { answers } => Some(answers.first()?.typed.as_str()),
        SoFar::Use { words, .. } => Some(words),
        SoFar::Unknown => None,
    }
}

/// Answers to the request `approval`'s one question, as a draft keeps them.
fn answering(approval: &protocol::model::ApprovalId, so_far: AnswerSoFar) -> DecisionDraft {
    DecisionDraft { approval_id: approval.clone(), so_far: SoFar::Answers { answers: vec![so_far] } }
}

/// Has the agent ask a question with two options and a row to type another answer.
const A_QUESTION: &str = "ask:Which day?=Monday/Tuesday";

#[gpui_kit::test]
fn a_comment_being_written_is_there_when_the_app_opens_again_until_its_saved(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = Ui::open_with_a_repository(cx, &stack);
    let workspace = ui.new_workspace();
    let diff = open_a_diff(&mut ui);
    ui.start_comment(&diff, "a.txt", 2);
    ui.input("Why this word?");
    ui.wait("the hub to keep it", |_| {
        kept_comment(&stack, &workspace).is_some_and(|kept| kept.text == "Why this word?")
    });

    ui.open_again(&stack);

    let diff = open_a_diff(&mut ui);
    ui.wait("the comment being written", |ui| writing(ui, &diff).is_some_and(|w| w.text == "Why this word?"));
    assert_eq!(writing(&ui, &diff).unwrap().line, 2, "where it was left");
    ui.cx.update_window(ui.handle, |_, window, cx| diff.file.update(cx, |f, cx| f.save_draft(window, cx))).unwrap();
    ui.wait("saving it to clear what's kept", |_| kept_comment(&stack, &workspace).is_none());
}

#[gpui_kit::test]
fn whats_typed_in_answer_is_there_when_the_app_opens_again_until_its_sent(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = Ui::open_with_a_repository(cx, &stack);
    ui.new_workspace();
    let chat = ui.active_chat();
    ui.ask(A_QUESTION);
    ui.click(id("question-other"));
    ui.input("Friday");
    let kept = || stack.client().session_get(&chat).unwrap().decision_draft;
    ui.wait("the hub to keep it", |_| typed_in_answer(kept().as_ref()) == Some("Friday"));

    ui.open_again(&stack);

    ui.wait("the question", |ui| ui.has(id("question")));
    ui.wait("what was typed in answer", |ui| typed_in_answer(so_far(ui).as_ref()) == Some("Friday"));
    ui.click(id("question-send"));
    ui.wait("sending it to clear what's kept", |_| kept().is_none());
}

/// What the hub kept in answer to a question is taken as the question is asked, as it is in a chat that's waiting when
/// the window opens. One changed elsewhere is taken as a record changes, which after the app opens again a real hub's
/// often do, so a fake hub's, which never change, leave it to the asking to bring it back.
#[gpui_kit::test]
fn whats_kept_in_answer_is_taken_as_the_question_is_asked_though_no_record_changes_after(cx: &mut TestAppContext) {
    let asked = Question { header: Some("Day".into()), ..question("Which day?", &["Monday", "Tuesday"], false) };
    let request =
        ApprovalRequest { tool_use_id: Some("toolu-1".into()), ..approval_request("approval-1", asking(vec![asked])) };
    let asking = typed_call("msg-1", "toolu-1", Call::Questions);
    let events = first_turn(user_prompt("Ask me"), [asking, request.into()]);
    let (mut world, chat) = one_chat(SessionStatus::WaitingApproval, events);
    let typed = AnswerSoFar { picked: Vec::new(), typed: "Friday".to_string(), other: true };
    let kept = answering(&"approval-1".into(), typed);
    world.sessions.last_mut().unwrap().decision_draft = Some(kept.clone());

    let (_fake, mut ui) = open_on_the_chat(cx, world, &chat);

    ui.wait("the question", |ui| ui.has(id("question")));
    ui.wait("what was typed in answer", |ui| so_far(ui).as_ref() == Some(&kept));
}

/// A comment changed elsewhere shows in the box, which keeps the focus as the change moves it, and goes once it's put
/// away there. One that can't be saved, as one changing a comment the hub doesn't have can't, comes back in its box,
/// and the hub keeps it until a save reaches it, so nothing typed is lost, even if the app quits. A diff made only
/// after a comment was written on it elsewhere opens its box.
#[gpui_kit::test]
fn a_comment_written_elsewhere_shows_in_the_box_on_the_diff_and_one_that_couldnt_be_saved_comes_back(
    cx: &mut TestAppContext,
) {
    let stack = Stack::new();
    let mut ui = Ui::open_with_a_repository(cx, &stack);
    let workspace = ui.new_workspace();
    let diff = open_a_diff(&mut ui);
    ui.start_comment(&diff, "a.txt", 2);
    ui.input("Why this word?");
    ui.view().drafts().flushed().recv().unwrap();
    let changed = CommentDraft { line: 1, text: "Why not another?".to_string(), ..writing(&ui, &diff).unwrap() };

    stack.client().workspace_comment_draft(&workspace, Some(&changed)).unwrap();

    ui.wait("what was typed elsewhere", |ui| writing(ui, &diff).as_ref() == Some(&changed));
    ui.input(" Or this?");
    assert_eq!(writing(&ui, &diff).unwrap().text, "Why not another? Or this?", "typing goes on in the box");
    ui.view().drafts().flushed().recv().unwrap();
    stack.client().workspace_comment_draft(&workspace, None).unwrap();
    ui.wait("the box to go once it's put away elsewhere", |ui| writing(ui, &diff).is_none());

    a_comment_that_couldnt_be_saved_comes_back_in_its_box(&mut ui, &stack, &workspace, &diff);
    a_diff_opened_after_a_comment_was_written_elsewhere_opens_its_box(&mut ui, &stack);
}

/// Here the box changes a comment the hub doesn't have, so the save is refused.
fn a_comment_that_couldnt_be_saved_comes_back_in_its_box(
    ui: &mut Ui<'_>,
    stack: &Stack,
    at: &WorkspaceId,
    diff: &Diff,
) {
    let kept = CommentDraft {
        path: "a.txt".to_string(),
        side: DiffSide::New,
        line: 2,
        editing: Some("gone".into()),
        text: "Why?".to_string(),
    };
    stack.client().workspace_comment_draft(at, Some(&kept)).unwrap();
    ui.wait("the box the comment was left in", |ui| writing(ui, diff).as_ref() == Some(&kept));

    ui.cx.update_window(ui.handle, |_, window, cx| diff.file.update(cx, |f, cx| f.save_draft(window, cx))).unwrap();

    ui.wait("the refusal", |ui| ui.view().error.is_some());
    assert!(ui.view().error.clone().unwrap().contains("Couldn't save that comment"));
    ui.wait("the box to come back", |ui| writing(ui, diff).as_ref() == Some(&kept));
    ui.view().drafts().flushed().recv().unwrap();
    assert_eq!(kept_comment(stack, at), Some(kept), "the hub still keeps it");
}

fn a_diff_opened_after_a_comment_was_written_elsewhere_opens_its_box(ui: &mut Ui<'_>, stack: &Stack) {
    // Hidden in every workspace, so the next one's diff is made only as it's shown.
    if ui.changes_open() {
        ui.click("toggle-diff");
    }
    let workspace = ui.new_workspace();
    std::fs::write(ui.worktree(&workspace).join("a.txt"), "one\ntwo\n").unwrap();
    let pane = ui.pane().unwrap();
    assert!(ui.cx.read_entity(&pane, |p, _| p.diff.is_none()), "no diff until it's shown");
    let kept = CommentDraft {
        path: "a.txt".to_string(),
        side: DiffSide::New,
        line: 2,
        editing: None,
        text: "Why?".to_string(),
    };

    stack.client().workspace_comment_draft(&workspace, Some(&kept)).unwrap();
    let heard = |ui: &mut Ui<'_>| ui.cx.read_entity(&pane, |p, _| p.workspace().comment_draft.is_some());
    ui.wait("the workspace's record to say it", heard);

    let diff = open_a_diff(ui);
    ui.wait("the box the comment was left in, on the new diff", |ui| writing(ui, &diff).as_ref() == Some(&kept));
}

/// Delivers a session record whose `decision_draft` changed elsewhere.
fn decision_draft_elsewhere(ui: &mut Ui<'_>, chat: &SessionId, draft: Option<DecisionDraft>) {
    let current = ui.view().records().session(chat).unwrap().clone();
    let updated = Session { decision_draft: draft, rev: Rev::new(current.rev.get() + 1), ..current };
    ui.view().feed().unwrap().take_record(Record::Session(updated));
}

/// The last `session_decision_draft` sent to the fake hub.
fn last_decision_draft(asked: &Asked) -> Option<DecisionDraft> {
    let value = asked.last("session_decision_draft")?;
    serde_json::from_value(value.get("draft")?.clone()).ok()?
}

/// What's chosen or typed elsewhere shows in the question, and going to the typing row here with nothing chosen keeps
/// nothing, so it doesn't undo it.
#[gpui_kit::test]
fn an_answer_changed_elsewhere_shows_in_the_question_and_going_to_the_typing_row_doesnt_undo_it(
    cx: &mut TestAppContext,
) {
    let asked_question =
        Question { header: Some("Day".into()), ..question("Which day?", &["Monday", "Tuesday"], false) };
    let question_id = ApprovalId::from("approval-1");
    let request = ApprovalRequest {
        tool_use_id: Some("toolu-1".into()),
        ..approval_request(question_id.as_str(), asking(vec![asked_question]))
    };
    let events = first_turn(user_prompt("Ask me"), [typed_call("msg-1", "toolu-1", Call::Questions), request.into()]);
    let (world, chat) = one_chat(SessionStatus::WaitingApproval, events);
    let asked = world.asked.clone();
    let (_fake, mut ui) = open_on_the_chat(cx, world, &chat);
    ui.wait("the question", |ui| ui.has(id("question")));
    // Choosing nothing, so there's nothing to keep.
    ui.click(id("question-other"));

    let elsewhere = AnswerSoFar { picked: vec![1], typed: String::new(), other: false };
    let chosen = answering(&question_id, elsewhere);
    decision_draft_elsewhere(&mut ui, &chat, Some(chosen.clone()));

    ui.wait("what was chosen elsewhere", |ui| so_far(ui).as_ref() == Some(&chosen));
    ui.view().drafts().flushed().recv().unwrap();
    assert_eq!(asked.count("session_decision_draft"), 0, "nothing from here replaced it");

    ui.click(id("question-answer-0"));
    ui.view().drafts().flushed().recv().unwrap();
    let elsewhere = AnswerSoFar { picked: Vec::new(), typed: "Friday".to_string(), other: true };
    let typed = answering(&question_id, elsewhere);
    decision_draft_elsewhere(&mut ui, &chat, Some(typed.clone()));

    ui.wait("what was typed elsewhere", |ui| so_far(ui).as_ref() == Some(&typed));
}

/// A tool's use is asked as a question whose rows are `client_core::ToolUseAnswer::ALL`, in the order every client
/// shows them, and the row chosen is kept by name, so it means the same elsewhere.
#[gpui_kit::test]
fn whats_chosen_and_typed_for_a_tools_use_is_kept_and_shows_wherever_its_asked(cx: &mut TestAppContext) {
    let removal_cmd = r#"rm -rf "$(cat nothing-here)""#;
    let says_its_for = "Run a command the test asked for";
    let removal = Command { description: Some(says_its_for.to_string()), ..typed_command(removal_cmd) };
    let approval_id = ApprovalId::from("approval-1");
    let request = ApprovalRequest {
        tool_use_id: Some("toolu-1".into()),
        ..approval_request(approval_id.as_str(), Asks::Call { call: Call::Command(removal) })
    };
    let events = first_turn(
        user_prompt(&format!("tool:{removal_cmd}")),
        [command("msg-1", "toolu-1", removal_cmd, Some(says_its_for)), request.into()],
    );
    let (world, chat) = one_chat(SessionStatus::WaitingApproval, events);
    let asked = world.asked.clone();
    let (_fake, mut ui) = open_on_the_chat(cx, world, &chat);
    ui.wait("the request", |ui| ui.has(id("question")));

    ui.click(id("question-answer-0"));
    let chose =
        |draft: &DecisionDraft, choice| matches!(draft.so_far, SoFar::Use { chosen, .. } if chosen == Some(choice));
    ui.wait("Allow to be kept", |_| last_decision_draft(&asked).is_some_and(|draft| chose(&draft, UseChoice::Allow)));

    ui.click(id("question-other"));
    ui.input("Use its full path");
    ui.wait("what's typed to be kept", |_| {
        typed_in_answer(last_decision_draft(&asked).as_ref()) == Some("Use its full path")
    });

    // Chosen elsewhere, it's chosen here, and an Enter as it comes, meant for what was chosen here, sends nothing.
    ui.press("escape");
    let deny = SoFar::Use { chosen: Some(UseChoice::Deny), words: String::new(), writing: false };
    let denied_elsewhere = DecisionDraft { approval_id, so_far: deny };
    decision_draft_elsewhere(&mut ui, &chat, Some(denied_elsewhere.clone()));
    ui.wait("Deny to be chosen here", |ui| so_far(ui).as_ref() == Some(&denied_elsewhere));
    ui.press("enter");
    ui.frame();
    assert_eq!(ui.session_status(), Some(SessionStatus::WaitingApproval), "nothing was sent");
    assert_eq!(asked.count("session_decide"), 0, "nothing was sent");

    // Cleared elsewhere, it goes here too.
    decision_draft_elsewhere(&mut ui, &chat, None);
    ui.wait("it to go here", |ui| so_far(ui).is_none());
}
