use super::*;
use crate::capability::calls::{Call, CallOutput};
use crate::event::{CommandEnd, ContentBlock, EventTiming};
use crate::fixtures::{image, item};
use crate::model::{ClientDevice, Place, RunId, Seq};
use crate::tail::{BlockKind, Tail, TailBlock, TailMessage};

#[test]
fn an_unknown_body_is_neutral_but_a_malformed_known_body_is_rejected() {
    // A future fact with a field, then a notice missing its text.
    assert_eq!(rrpc::decode::<Body>(&[0x82, 0x18, 90, 0xa1, 1, 0x62, b'o', b'k']), Ok(Body::Unknown));
    assert_eq!(rrpc::decode::<Body>(&[0x82, 0x18, 30, 0xa0]), Err(rrpc::Error::Malformed));
    // A tool with an unreadable native payload.
    assert_eq!(
        rrpc::decode::<ContentBlock>(&[0x82, 3, 0xa2, 1, 0x61, b'a', 2, 0x41, b'{']),
        Err(rrpc::Error::Malformed)
    );
}

#[test]
fn item_identity_and_output_versions_keep_their_wire_tags() {
    let order = Order { position: Place::new(9), id: ItemId { seq: Seq::new(4), member: 2 } };
    assert_eq!(rrpc::encode(order).unwrap(), [0xa2, 1, 9, 2, 0xa2, 1, 4, 2, 2]);
    let passage = Passage { version: Seq::new(6), range: Span { start: 0, end: 8 } };
    assert_eq!(rrpc::encode(passage).unwrap(), [0xa2, 1, 6, 2, 0xa2, 1, 0, 2, 8]);
}

#[test]
fn structured_agent_data_and_attached_images_survive_a_reader_update() {
    let block = ContentBlock::Call {
        id: "c".into(),
        call: Call::Other { tool: "inspect".into(), input: serde_json::json!({"nested":[true,2,null]}) },
    };
    let mut value = item(
        Seq::FIRST,
        Body::Assistant { message_id: Some("m".into()), model: None, first_index: Some(4), block: Some(block) },
    );
    value.timing = Some(EventTiming::hub(10));
    value.reply = Some(Box::new(Reply {
        source: ItemId { seq: Seq::new(5), member: 1 },
        output: CallOutput::Words { text: "reason".into() },
        is_error: true,
        denied: None,
        images: vec![image("a")],
    }));
    let data = rrpc::encode(&value).unwrap();
    let received: Item = rrpc::decode(&data).unwrap();
    assert_eq!(received, value);
    assert_eq!(received.version(Field::Output), Some(Seq::new(5)));
    assert!(!received.command_output());
}

#[test]
fn a_long_live_reply_preserves_the_newest_block_and_its_identity() {
    let block = |index, text| TailBlock { thinking_form: None, index, kind: BlockKind::Text, tool_name: None, text };
    let suffix = block(8, "done".into());
    let mut tail = Tail::default();
    let message = TailMessage {
        run: Some(RunId::new(4)),
        message_id: "message".into(),
        subagent: None,
        blocks: vec![block(7, "草".repeat(Writing::MAX_BYTES)), suffix.clone()],
    };
    tail.messages.push(message);
    let writing = Writing::new(tail);
    let bytes = rrpc::encode(&writing).unwrap();
    assert!(bytes.len() <= Writing::MAX_BYTES);
    let read: Writing = rrpc::decode(&bytes).unwrap();
    assert!(read.partial);
    let message = &read.tail.messages[0];
    assert_eq!(message.run, Some(RunId::new(4)));
    assert!(message.blocks[0].text.ends_with('草'));
    assert_eq!(message.blocks[1], suffix);
}

#[test]
fn a_cancellation_survives_the_wire_as_a_known_decision() {
    let mut ask = item(
        Seq::FIRST,
        Body::ApprovalRequested {
            approval_id: "p".into(),
            request: Box::new(crate::fixtures::approval_request("p", crate::fixtures::plan("Draft")).request),
            asked_by: None,
            tool_use_id: None,
        },
    );
    ask.approval =
        Some(Box::new(Approval { source: ItemId { seq: Seq::new(2), member: 0 }, decision: None, by_setting: false }));
    let data = rrpc::encode(&ask).unwrap();
    assert_eq!(rrpc::decode::<Item>(&data).unwrap(), ask);
}

#[test]
fn a_commands_output_is_versioned_by_what_said_it_ended() {
    let source = ItemId { seq: Seq::new(7), member: 0 };
    let end = CommandEnd::Exited { status: 0 };
    let ended = Ended { source, end, quoted: Some("done".into()), output: "done".into(), truncated: false };
    let command = Command {
        id: "c".into(),
        on: ClientDevice { id: "mini".into(), name: "Mac mini".into() },
        command: "make".into(),
        folder: None,
        state: CommandState::Ended(Box::new(ended)),
    };
    let mut value = item(Seq::FIRST, Body::Command(Box::new(command)));

    assert_eq!(rrpc::decode::<Item>(&rrpc::encode(&value).unwrap()).unwrap(), value);
    assert_eq!((value.text(Field::Command), value.version(Field::Command)), (Some("make"), Some(Seq::FIRST)));
    assert_eq!((value.text(Field::Output), value.version(Field::Output)), (Some("done"), Some(Seq::new(7))));
    assert!(value.restore(Field::Output, "all of it".into()));
    assert_eq!(value.text(Field::Output), Some("all of it"));
}

#[test]
fn a_find_page_identifies_each_destination_without_sending_the_text_or_individual_matches() {
    let through = Seq::new(92);
    let order = Order { position: Place::new(3), id: ItemId { seq: Seq::new(2), member: 1 } };
    let range = Span { start: 65_536, end: 131_072 };
    let passage = Passage { version: through, range };
    let page = Matches::Found {
        through,
        hits: vec![
            Hit { order, count: 1, title: None, output: None },
            Hit { order, count: 32_768, title: None, output: Some(passage) },
        ],
    };
    let wire = rrpc::encode(&page).unwrap();
    assert!(wire.len() < 128);
    assert_eq!(rrpc::decode::<Matches>(&wire).unwrap(), page);
}
