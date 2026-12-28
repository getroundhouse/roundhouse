use protocol::capability::approvals::Decision;
use protocol::capability::asking::QuestionAnswer;
use protocol::capability::calls::output::Ended;
use protocol::client::reader::{Body, Command, CommandState, Field, ItemId, Order};
use protocol::event::{CommandEnd, ContentBlock, EventBody, TaskChange, TaskOutcome};
use protocol::fixtures::{self, events, on_computer};
use protocol::model::{InteractionMode, Place, PromptFrom, QuestionReply, RunId, Seq};

use super::*;
use crate::Role;

fn id(n: u64) -> ItemId {
    ItemId { seq: Seq::new(n), member: 0 }
}

fn input(event: &EventBody) -> Input<'_> {
    Input {
        event,
        order: Order { position: Place::FIRST, id: id(1) },
        place: Place::FIRST,
        run: Some(RunId::new(8)),
        interaction: InteractionMode::Typing,
        timing: None,
        agent: None,
        recorded_at_ms: 45,
        delivery: Delivery::Unreported,
        preview: None,
        paired: None,
    }
}

fn source(role: Role, n: u64, event: &EventBody) -> Link<'_> {
    Link { role, source: id(n), event, child: None, task: None, preview: None, delivery: Delivery::Unreported }
}

#[test]
fn the_conversation_keeps_inputs_for_mode_changes_and_retry() {
    assert!(context_only(&fixtures::turn_init(None)));
    assert!(!context_only(&fixtures::turn_init(Some(fixtures::plan_mode()))));
    assert!(!context_only(&EventBody::CompactionAsked { client_msg_id: None, keeping: None }));
}

#[test]
fn each_saved_member_replaces_its_own_live_block() {
    let mut event = events::within("sub", events::text("m", "before"));
    let EventBody::Assistant { blocks, first_index, .. } = &mut event else { unreachable!() };
    *first_index = Some(7);
    blocks.push(ContentBlock::Thinking { text: "why".into() });
    assert_eq!(member_count(&event), 2);
    let mut read = input(&event);
    read.order.id.member = 1;
    let saved = item(read, &[]).unwrap();
    assert_eq!(saved.text(Field::Body), Some("why"));
    assert_eq!(saved.run, Some(RunId::new(8)));
    let Body::Assistant { block, first_index, message_id, .. } = saved.body else { unreachable!() };
    assert_eq!(first_index.unwrap() + saved.order.id.member, 8);
    assert_eq!(message_id, Some("m".into()));
    assert_eq!(block, Some(ContentBlock::Thinking { text: "why".into() }));
    let mut nonexistent = input(&event);
    nonexistent.order.id.member = 2;
    assert!(item(nonexistent, &[]).is_none());
}

#[test]
fn the_result_versions_the_output_even_when_the_background_task_later_fails() {
    let event = events::command("m", "call", "build", None);
    let task = protocol::model::TaskId::from("task");
    let result = events::typed_result(
        "call",
        fixtures::command_output("", None, Ended::Backgrounded { task: task.clone() }),
        false,
    );
    let end = EventBody::TaskChanged {
        task: task.clone(),
        call: None,
        change: TaskChange::Ended,
        outcome: Some(TaskOutcome::Failed),
    };
    let returned = Link {
        preview: Some(Preview { bytes: 9_000_000, preview: "first".into() }),
        ..source(Role::Result, 42, &result)
    };
    let ended = Link { task: Some(&task), ..source(Role::Outcome, 105, &end) };
    let saved = item(input(&event), &[returned, ended]).unwrap();
    assert_eq!(saved.text(Field::Output), Some("first"));
    assert!(saved.command_output());
    assert_eq!(saved.partials[0].version, Seq::new(42));
    assert_eq!(saved.partials[0].bytes, 9_000_000);
    assert!(!saved.reply.unwrap().is_error);
    assert_eq!(saved.background.unwrap().outcome, Some(TaskOutcome::Failed));
}

#[test]
fn only_a_matching_link_attaches_a_result_and_a_drop_cannot_erase_it() {
    let event = events::command("m", "call", "build", None);
    let result = events::typed_result("call", fixtures::command_output("failed", Some(1), Ended::Exited), true);
    let drop = EventBody::ToolCallDropped { tool_use_id: "call".into() };
    let bad = events::command("m", "another", "build", None);
    assert!(item(input(&bad), &[source(Role::Result, 4, &result)]).unwrap().reply.is_none());
    let saved = item(input(&event), &[source(Role::Dropped, 2, &drop), source(Role::Result, 4, &result)]).unwrap();
    assert_eq!(saved.dropped, Some(Seq::new(2)));
    assert!(saved.reply.unwrap().is_error);
}

#[test]
fn a_large_copyable_reply_has_a_utf8_preview_and_can_be_restored() {
    let text = "猫".repeat(8_000);
    let event = events::replied(&text, 2, 0.1);
    let mut saved = item(input(&event), &[]).unwrap();
    let short = saved.text(Field::Body).unwrap();
    assert!(text.starts_with(short) && !short.is_empty() && short.len() < text.len());
    assert_eq!(saved.partials[0].bytes, 24_000);
    let full = full_item(input(&event), &[]).unwrap();
    assert_eq!(full.text(Field::Body), Some(text.as_str()));
    assert!(saved.restore(Field::Body, text));
    assert!(saved.partials.is_empty());
    assert_eq!(saved, full);
}

#[test]
fn a_dropped_answer_reopens_the_question_and_a_later_reply_replaces_it() {
    let asked =
        EventBody::QuestionAsked { question_id: "q".into(), questions: Vec::new(), reply: None, withdrawn: None };
    let mut answer = events::user_prompt("answer");
    let EventBody::UserPrompt { from, .. } = &mut answer else { unreachable!() };
    *from = PromptFrom::QuestionReply {
        question_id: "q".into(),
        asked: Seq::FIRST,
        asked_at: Place::FIRST,
        reply: Box::new(QuestionReply { by: None, answers: vec![QuestionAnswer::default()] }),
    };
    let dropped = Link { delivery: Delivery::Dropped(Seq::new(3)), ..source(Role::Answer, 2, &answer) };
    let next = Link { delivery: Delivery::Waiting, ..source(Role::Answer, 4, &answer) };
    let one = item(input(&asked), std::slice::from_ref(&dropped)).unwrap();
    assert!(matches!(one.body, Body::QuestionAsked { reply: None, .. }));
    let two = item(input(&asked), &[dropped, next]).unwrap();
    let Body::QuestionAsked { reply: Some(reply), .. } = two.body else { unreachable!() };
    assert_eq!(reply.prompt, Seq::new(4));
    assert_eq!(two.delivery, Delivery::Waiting);
}

#[test]
fn a_cancelled_approval_is_distinct_from_one_still_open() {
    let ask = fixtures::approval_request("a", fixtures::plan("plan")).into();
    let cancelled = fixtures::cancelled("a");
    let denied = fixtures::decided("a", fixtures::deny(None));
    assert!(item(input(&ask), &[]).unwrap().approval.is_none());
    let closed = item(input(&ask), &[source(Role::Resolution, 2, &cancelled)]).unwrap();
    assert!(closed.approval.unwrap().decision.is_none());
    let closed = item(input(&ask), &[source(Role::Resolution, 2, &denied)]).unwrap();
    assert!(matches!(closed.approval.unwrap().decision.as_deref(), Some(Decision::Deny { .. })));
}

#[test]
fn a_child_keeps_its_launch_across_starts_and_only_an_explicit_cause_gets_a_report() {
    let event =
        events::typed_call("m", "start", protocol::capability::calls::Call::Subagent(fixtures::typed_subagent("work")));
    let start = fixtures::subagent_started("start", false);
    let first = events::subagent_ended("start", "one", 2);
    let second = events::subagent_ended("start", "two", 3);
    let links = [
        source(Role::Launch, 2, &start),
        source(Role::Report, 3, &first),
        source(Role::Restart, 5, &start),
        source(Role::Report, 6, &second),
    ];
    let mut working = full_item(input(&event), &links[..2]).unwrap();
    assert_eq!(working.text(Field::Report), Some("one"));
    apply(&mut working, &links[2..3]);
    assert_eq!(working.invocations[0].report, None);
    assert_eq!(working.text(Field::Report), None);
    let launch = item(input(&event), &links).unwrap();
    assert_eq!(launch.invocations.len(), 2);
    assert!(!launch.invocations[1].cause);
    let earlier = &launch.invocations[0];
    assert_eq!(earlier.start, id(2));
    assert_eq!(earlier.end, Some(id(3)));
    assert_eq!(earlier.outcome, Some(TaskOutcome::Finished));
    assert_eq!(earlier.report, None);
    assert_eq!(launch.text(Field::Report), Some("two"));
    assert_eq!(launch.version(Field::Report), Some(Seq::new(6)));
    let other = events::command("m", "send", "check", None);
    let unrelated = item(input(&other), &[source(Role::Report, 6, &second)]).unwrap();
    assert!(unrelated.invocations.is_empty());
    let cause = item(input(&other), &[source(Role::Cause, 5, &start), source(Role::Report, 6, &second)]).unwrap();
    assert!(cause.invocations[0].cause);
    assert_eq!(cause.text(Field::Report), Some("two"));
}

#[test]
fn moving_a_proposal_response_keeps_the_answered_revision_and_attachments() {
    let mut event = events::user_prompt("Accepted");
    let EventBody::UserPrompt { from, prompt, client_msg_id } = &mut event else { unreachable!() };
    *from = PromptFrom::ProposalResponse {
        proposal: "p".into(),
        revision: protocol::model::RevisionNumber::FIRST,
        by: Some("writer".into()),
    };
    *client_msg_id = Some("pending".into());
    prompt.files.push(fixtures::image("sketch"));
    let mut read = input(&event);
    read.order.position = Place::new(9);
    read.delivery = Delivery::Taken(Seq::new(10));
    let saved = item(read, &[]).unwrap();
    assert_eq!(saved.order.position, Place::new(9));
    assert_eq!(saved.place, Place::FIRST);
    assert_eq!(saved.order.id, id(1));
    assert_eq!(saved.delivery, Delivery::Taken(Seq::new(10)));
    let EventBody::UserPrompt { client_msg_id, prompt, from } = event else { unreachable!() };
    assert_eq!(saved.body, Body::UserPrompt { client_msg_id, prompt, from });
    assert_eq!(saved.version(Field::Body), Some(Seq::FIRST));
}

fn command(asked: &EventBody, links: &[&EventBody]) -> Command {
    let links: Vec<_> = (2..).zip(links).map(|(n, event)| source(Role::Command, n, event)).collect();
    let Body::Command(command) = item(input(asked), &links).unwrap().body else { panic!("not a command") };
    *command
}

#[test]
fn a_commands_item_says_how_far_it_has_got() {
    let make = on_computer("c", "Mac mini", "make");
    let (asked, needs, started) = (make.asked(), make.needs_approval("ask"), make.started());

    assert_eq!((command(&asked, &[]).state, command(&asked, &[]).folder), (CommandState::Starting, None));
    let waiting = command(&asked, &[&needs]);
    assert_eq!(waiting.state, CommandState::Asked { approval: "ask".into() });
    assert_eq!(waiting.folder.as_deref(), Some("/Users/ada"));
    assert_eq!(command(&asked, &[&needs, &started]).state, CommandState::Running);
}

#[test]
fn a_command_whose_result_comes_back_after_it_was_lost_shows_the_result() {
    let make = on_computer("c", "Mac mini", "make");
    let (lost, exited) = (make.ended(CommandEnd::Lost { started: true }), make.exited(0, "built\n", ""));

    let CommandState::Ended(ended) = command(&make.asked(), &[&make.started(), &lost, &exited]).state else {
        panic!("not ended")
    };

    assert_eq!((ended.end, ended.source), (CommandEnd::Exited { status: 0 }, id(4)));
    assert_eq!((ended.quoted.as_deref(), ended.output.as_str()), (Some("built"), "built\n"));
}

#[test]
fn a_commands_line_quotes_a_short_result_or_why_it_failed() {
    let make = on_computer("c", "Mac mini", "make");
    let said = |status, stdout: &str, stderr: &str| {
        let CommandState::Ended(ended) = command(&make.asked(), &[&make.exited(status, stdout, stderr)]).state else {
            panic!("not ended")
        };
        (ended.quoted, ended.output)
    };
    let quotes = |quoted: &str, output: &str| (Some(quoted.to_owned()), output.to_owned());

    assert_eq!(said(0, "one\ntwo\n", "warning\n"), (None, "one\ntwo\nwarning\n".to_owned()));
    assert_eq!(said(0, &"x".repeat(61), "").0, None);
    assert_eq!(said(65, "ran\n", "\nNo such scheme\nmore"), quotes("No such scheme", "ran\n\nNo such scheme\nmore"));
    assert_eq!(said(1, "  not found\n", ""), quotes("not found", "  not found\n"));
}

/// A client gets the start of a long output, and what the line quotes comes whole.
#[test]
fn a_long_output_is_read_apart_from_its_command() {
    let make = on_computer("c", "Mac mini", "make");
    let (asked, ended) = (make.asked(), make.exited(2, &"log\n".repeat(8_000), "No rule to make it"));

    let mut read = item(input(&asked), &[source(Role::Command, 9, &ended)]).unwrap();

    let [partial] = &read.partials[..] else { panic!("{:?}", read.partials) };
    assert_eq!((partial.field, partial.version), (Field::Output, Seq::new(9)));
    let Body::Command(command) = &read.body else { panic!("not a command") };
    let CommandState::Ended(short) = &command.state else { panic!("not ended") };
    assert_eq!(short.quoted.as_deref(), Some("No rule to make it"));
    let whole = full_item(input(&asked), &[source(Role::Command, 9, &ended)]).unwrap();
    assert!(read.restore(Field::Output, whole.text(Field::Output).unwrap().to_owned()));
    assert_eq!(read, whole);
}
