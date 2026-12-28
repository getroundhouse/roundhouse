use client_core::session_log::{PromptState, SessionLog};
use protocol::capability::approvals::{Asks, Decision};
use protocol::capability::asking::QuestionAnswer;
use protocol::capability::calls::Call;
use protocol::capability::calls::output::Ended;
use protocol::client::reader::{
    Approval, Background, Body, Delivery, Document, Field, Invocation, Item, ItemId, Part, Partial, Reply,
};
use protocol::event::{ContentBlock, TaskOutcome};
use protocol::find::Needle;
use protocol::fixtures::{
    command_output, image, item, proposal, typed_call, typed_command, typed_result, typed_subagent,
};
use protocol::model::{Place, RevisionNumber, Seq};
use protocol::prompt::{Prompt, PromptFrom};

use super::around::{Around, Asked, Settled};
use super::repeated::Groups;
use super::{found_in_row, key_of};
use crate::find::Part as Text;
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::transcript::Model;

fn document() -> Document {
    Document { chat: "s".into(), child: None }
}

fn window(items: Vec<Item>) -> SessionLog {
    SessionLog::from_items(&document(), items)
}

fn assistant(seq: u64, member: u32, block: ContentBlock) -> Item {
    let mut item = item(
        Seq::new(seq),
        Body::Assistant { message_id: Some("message".into()), model: None, first_index: Some(5), block: Some(block) },
    );
    item.order.id.member = member;
    item
}

fn command(seq: u64, member: u32) -> Item {
    assistant(seq, member, typed_call("same", Call::Command(typed_command("make"))))
}

fn search(member: u32) -> Item {
    use protocol::capability::calls::call::CommandPart;
    let mut search = typed_command("rg route");
    search.parts = vec![CommandPart::Search { pattern: Some("route".into()), path: None }];
    let mut call = assistant(1, member, typed_call("same", Call::Command(search)));
    call.reply = Some(result(80, "preview"));
    call
}

fn result(seq: u64, text: &str) -> Box<Reply> {
    Box::new(Reply {
        source: ItemId { seq: Seq::new(seq), member: 0 },
        output: command_output(text, Some(0), Ended::Exited),
        is_error: false,
        denied: None,
        images: Vec::new(),
    })
}

fn around<'a>(log: &'a SessionLog, m: &Model, seq: u64) -> Around<'a> {
    Around::at(log, m, Seq::new(seq))
}

#[test]
fn a_window_starting_inside_a_message_uses_original_members_and_only_linked_results() {
    let mut call = command(8, 3);
    let id = call.order.id;
    call.reply = Some(result(900, "linked"));
    call.reply.as_mut().unwrap().images.push(image("chart"));
    call.background = Some(Background { task: "worker".into(), outcome: Some(TaskOutcome::Failed) });
    let other = command(8, 4);
    let text = assistant(8, 5, ContentBlock::text("linked text"));
    let output = typed_result("same", command_output("separate", Some(0), Ended::Exited), false);
    let unpaired = item(Seq::new(9), Body::AgentUser { block: Some(output.clone()) });
    let mut paired = item(Seq::new(900), Body::AgentUser { block: Some(output) });
    paired.paired = Some(id);
    let log = window(vec![call, other, text, unpaired, paired]);
    let mut model = Model::default();
    let key = ItemKey::Block("message".into(), 8);
    assert_eq!(key_of(log.item(id).unwrap()), key);
    model.folds.choose(key.clone(), Fold::Output, true);
    let row = around(&log, &model, 8);
    assert_eq!(row.blocks.len(), 3);
    assert_eq!(row.blocks[0].position, 3);
    let answer = row.blocks[0].reply.result().unwrap();
    let linked = &log.item(id).unwrap().reply.as_ref().unwrap().output;
    assert!(std::ptr::eq(answer.output(), linked), "plain output stays borrowed from the item");
    assert_eq!(answer.shown(), "linked");
    assert_eq!(row.blocks[0].background.as_ref().unwrap().outcome, Some(TaskOutcome::Failed));
    assert_eq!(row.images().len(), 1);
    assert!(row.blocks[1].reply.result().is_none());
    let finds = |needle, row| found_in_row(&log, &model, &Needle::new(needle).unwrap(), row);
    let found = finds("linked", 7);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].id, (key.clone(), Text::Output));
    assert_eq!(found[0].opens, [(key, Fold::Output)]);
    assert_eq!(found[1].id, (ItemKey::Block("message".into(), 10), Text::Text));
    assert_eq!(finds("separate", 8).len(), 1);
    assert!(finds("separate", 899).is_empty());
}

#[test]
fn repeated_calls_group_across_covered_diagnostic_history() {
    let calls = [1, 500, 100_000].map(|seq| {
        let mut call = command(seq, 0);
        let Body::Assistant { message_id, .. } = &mut call.body else { unreachable!() };
        *message_id = Some(format!("message-{seq}").into());
        call
    });
    let log = window(calls.into());
    let groups = Groups::read(&log, |_| false);
    let last = groups.member(&ItemKey::Block("message-100000".into(), 5)).unwrap();
    assert_eq!(last.key(), &ItemKey::Block("message-1".into(), 5));
}

#[test]
fn a_dropped_call_breaks_only_its_group_even_when_the_agent_reuses_ids() {
    let mut calls: Vec<_> = (0..7).map(|i| command(1, i)).collect();
    calls[3].dropped = Some(Seq::new(500));
    let log = window(calls);
    let groups = Groups::read(&log, |_| false);
    let group = |index| groups.member(&ItemKey::Block("message".into(), index)).map(|member| member.key().clone());
    assert_eq!(group(7), Some(ItemKey::Block("message".into(), 5)));
    assert_eq!(group(8), None);
    assert_eq!(group(9), Some(ItemKey::Block("message".into(), 9)));
    assert!(matches!(around(&log, &Model::default(), 1).blocks[3].reply, super::around::Reply::Dropped));
}

#[test]
fn a_search_with_paged_output_groups_with_commands_as_it_is_drawn() {
    let mut call = search(2);
    let key = key_of(&call);
    let grouped = |item| {
        let log = window(vec![command(1, 0), command(1, 1), item]);
        Groups::read(&log, |_| false).member(&key).is_some()
    };

    assert!(!grouped(call.clone()));
    call.partials.push(Partial { field: Field::Output, version: Seq::new(80), bytes: 100_000 });
    assert!(grouped(call));
}

#[test]
fn find_shows_the_requested_excerpt_on_the_call_and_on_an_unpaired_result() {
    let call = search(0);
    let output = typed_result("same", command_output("preview", Some(0), Ended::Exited), false);
    let separate = item(Seq::new(2), Body::AgentUser { block: Some(output) });
    for (mut item, version) in [(call, 80), (separate, 2)] {
        let part = Part { document: document(), item: item.order.id, field: Field::Output, version: Seq::new(version) };
        item.partials.push(Partial { field: part.field, version: part.version, bytes: 100_000 });
        let row = usize::try_from(item.order.position.get() - 1).unwrap();
        let log = window(vec![item]);
        let mut model = Model::default();
        let needle = Needle::new("excerpt").unwrap();
        assert!(found_in_row(&log, &model, &needle, row).is_empty());
        let span = protocol::client::reader::Span { start: 60_000, end: 60_015 };
        model.partial_match = Some((part, span, "path:11:excerpt".to_string()));
        let drawing = around(&log, &model, u64::try_from(row).unwrap() + 1);
        let result = &drawing.blocks[0];
        assert!(result.chunked && result.excerpt);
        assert_eq!(result.reply.result().unwrap().shown(), "path:11:excerpt");
        let found = found_in_row(&log, &model, &needle, row);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id.1, Text::Output);
    }
}

#[test]
fn an_answer_and_a_waiting_prompt_share_a_place_without_repeating_the_queue() {
    let prompt = |n, from| {
        item(
            Seq::new(n),
            Body::UserPrompt {
                client_msg_id: Some(format!("sent-{n}").into()),
                prompt: Prompt::new("hidden receipt"),
                from,
            },
        )
    };
    let mut response =
        prompt(1, PromptFrom::ProposalResponse { proposal: "p".into(), revision: RevisionNumber::FIRST, by: None });
    response.delivery = Delivery::Taken(Seq::new(8));
    response.order.position = Place::new(8);
    let mut waiting = prompt(2, PromptFrom::Person);
    waiting.order.position = Place::new(8);
    waiting.delivery = Delivery::Waiting;
    let settled = item(Seq::new(8), Body::PromptTaken { prompt: Seq::FIRST });
    let mut text = assistant(9, 0, ContentBlock::text("Layout"));
    text.order.position = Place::new(8);
    let log = window(vec![response, waiting, settled, text]);
    let seqs: Vec<_> = super::recorded::Recorded::in_row(&log, 7)
        .filter(|message| super::rendering::drawn_in_row(message.first))
        .map(|message| log.drawing_seq(message.first.order.id.seq))
        .collect();
    assert_eq!(seqs, [Seq::new(8), Seq::new(9)]);
    let mut model = Model::default();
    let mut proposal = proposal("p");
    proposal.current.proposed.title = "Layout".into();
    model.proposals_by_id.insert(proposal.id.clone(), proposal.into());
    let found = found_in_row(&log, &model, &Needle::new("Layout").unwrap(), 7);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].id, (ItemKey::Event(Seq::FIRST, 0), Text::Title));
    assert!(found_in_row(&log, &model, &Needle::new("hidden").unwrap(), 7).is_empty());
    assert_eq!(super::tail::waiting(&log, &model).len(), 1);
    assert_eq!(around(&log, &model, 2).prompt, PromptState::Waiting);
}

#[test]
fn a_child_report_is_drawn_from_its_invocation_without_the_childs_log() {
    let mut call = assistant(1, 0, typed_call("agent", Call::Subagent(typed_subagent("Check the tests"))));
    let start = ItemId { seq: Seq::new(2), member: 0 };
    call.invocations.push(Invocation {
        child: "child".into(),
        start,
        report: Some("Passing".into()),
        outcome: Some(TaskOutcome::Finished),
        cause: false,
        end: Some(ItemId { seq: Seq::new(90), member: 0 }),
    });
    let log = window(vec![call]);
    let model = Model::default();
    let row = around(&log, &model, 1);
    let drawn = row.blocks[0].subagent.as_ref().unwrap().invocation.unwrap();
    let linked = log.item_of(Seq::FIRST).unwrap().invocations.last().unwrap();
    assert!(std::ptr::eq(drawn, linked));
    let found = found_in_row(&log, &model, &Needle::new("Passing").unwrap(), 0);
    assert_eq!(found[0].id.1, Text::Report);
}

#[test]
fn a_native_question_reads_its_linked_answer_outside_the_window() {
    let asks = Asks::Questions { questions: vec![protocol::fixtures::question("Which?", &[], false)] };
    let mut question = item(
        Seq::FIRST,
        Body::ApprovalRequested {
            approval_id: "q".into(),
            request: Box::new(protocol::capability::approvals::Request {
                asks,
                suggested: Vec::new(),
                always: false,
                why: None,
            }),
            tool_use_id: None,
            asked_by: None,
        },
    );
    let answers = vec![QuestionAnswer { typed: Some("the first".into()), picked: Vec::new() }];
    question.approval = Some(Box::new(Approval {
        source: ItemId { seq: Seq::new(900), member: 0 },
        decision: Some(Box::new(Decision::Answer { answers: answers.clone() })),
        by_setting: false,
    }));
    let log = window(vec![question]);
    let Some(Asked::Native { settled, .. }) = around(&log, &Model::default(), 1).asked else {
        panic!("missing question")
    };
    assert_eq!(settled, Settled::Answered(client_core::Answered(answers)));
}

#[test]
fn a_turn_offers_its_complete_reply_for_copy_and_read_aloud() {
    let mut ended = item(
        Seq::FIRST,
        Body::TurnEnded {
            outcome: protocol::event::TurnOutcome::Success,
            errors: Vec::new(),
            duration_ms: None,
            cost_usd: None,
            num_turns: None,
            started_at_ms: None,
            models: Vec::new(),
            tokens: None,
            reroutes: Vec::new(),
            only_compacted: false,
            request_failed: false,
            reply: None,
            result: Some("partial".into()),
        },
    );
    ended.partials.push(Partial { field: Field::Body, version: Seq::FIRST, bytes: 12 });
    let model = Model::default();
    let preview = window(vec![ended.clone()]);
    assert!(around(&preview, &model, 1).partial_body);
    assert!(ended.restore(Field::Body, "partial text".into()));
    let complete = window(vec![ended]);
    assert!(!around(&complete, &model, 1).partial_body);
    let item = complete.item_of(Seq::FIRST).unwrap();
    assert!(matches!(&item.body, Body::TurnEnded { result: Some(text), .. } if text == "partial text"));
}

#[test]
fn a_chat_question_carries_delivery_even_when_the_reply_is_outside_the_window() {
    let mut question = item(
        Seq::FIRST,
        Body::QuestionAsked {
            question_id: "q".into(),
            questions: vec![protocol::model::ChatQuestion {
                question: protocol::fixtures::question("Which?", &[], false),
                context: None,
            }],
            reply: Some(Box::new(protocol::model::SentQuestionReply {
                prompt: Seq::new(900),
                reply: protocol::model::QuestionReply {
                    by: None,
                    answers: vec![QuestionAnswer { typed: Some("the first".into()), picked: Vec::new() }],
                },
            })),
            withdrawn: None,
        },
    );
    question.delivery = Delivery::Taken(Seq::new(901));
    let log = window(vec![question]);
    let around = around(&log, &Model::default(), 1);
    assert_eq!(around.prompt, PromptState::Taken);
    assert!(matches!(around.asked, Some(Asked::Chat { .. })));
}

#[test]
fn a_denial_is_suppressed_only_when_the_hub_links_it_to_a_denied_call() {
    let mut resolved = item(
        Seq::new(300),
        Body::ApprovalResolved {
            approval_id: "request".into(),
            decision: Some(Box::new(protocol::fixtures::deny(None))),
            by_setting: false,
        },
    );
    let model = Model::default();
    for denial_shown in [false, true] {
        resolved.request = Some(Box::new(protocol::client::reader::Request {
            asks: Asks::Call { call: Call::Command(typed_command("make")) },
            asked_by: None,
            denial_shown,
        }));
        let log = window(vec![resolved.clone()]);
        let expected = if denial_shown { super::around::Closes::SaidElsewhere } else { super::around::Closes::Unsaid };
        assert_eq!(around(&log, &model, 300).closes, expected);
    }
}
