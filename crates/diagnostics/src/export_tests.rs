use protocol::capability::approvals::Asks;
use protocol::capability::calls::CallKind;
use protocol::event::{Again, EventBody, FailureKind};
use protocol::fixtures::{self, events};
use protocol::model::{RunId, Seq};
use serde_json::{Value, json};

use crate::export::{copied, event};
use crate::{Block, Category, Command, CommandEnd, Entry, Fact};

#[test]
fn the_same_fact_describes_a_tool_in_history_and_on_the_screen_without_copying_any_command_or_output() {
    let secret = "secret@example.test";
    for body in [
        events::command(secret, secret, secret, Some(secret)),
        events::exited(secret, secret, 17),
        events::mcp(secret, secret, secret, secret, serde_json::json!({"url":secret})),
        events::mcp_said(secret, secret, true),
        events::denied(secret, secret, Some(secret)),
    ] {
        let mut event = fixtures::event(Seq::FIRST, body);
        event.raw = Some(secret.into());
        let row = Entry::recorded(&event).unwrap();
        assert_eq!(row.fact.category(), Category::Tools);
        assert_eq!(row.fact.kind(), event.body.kind());
        assert!(!row.fact.title().is_empty());
        let json = crate::export::event(&row, |ms| ms.to_string()).to_string();
        assert!(!json.contains(secret));
        if json.contains("exit_code") && json.contains("command") {
            assert!(json.contains("17"));
        }
    }
}

#[test]
fn untrusted_strings_and_other_chats_never_become_diagnostic_fields() {
    let secret = "roundhouse://chat/sensitive";
    let ask = fixtures::approval_request(secret, Asks::Plan { plan: secret.into(), file: Some(secret.into()) });
    for body in [
        ask.because(secret).into(),
        fixtures::request_failed(secret, Some(secret)),
        events::user_prompt(secret),
        EventBody::AgentChanged {
            from: protocol::model::AgentKind::Claude,
            to: protocol::model::AgentKind::Codex,
            from_name: secret.into(),
            to_name: secret.into(),
            history: protocol::capability::conversation::HistoryFormat::Messages,
        },
        EventBody::QuestionWithdrawn { question_id: secret.into(), asked: Seq::FIRST, why: secret.into() },
        events::text(secret, secret),
        events::thought(secret, secret),
        events::subagent_started(secret, secret, secret, secret),
        events::subagent_ended(secret, secret, 8),
        EventBody::AgentExited {
            reason: protocol::event::ExitReason::Unexpected,
            code: None,
            signal: Some(9),
            stderr_tail: vec![secret.into()],
        },
    ] {
        let event = fixtures::event(Seq::FIRST, body);
        let row = Entry::recorded(&event).unwrap();
        assert_eq!(row.fact.kind(), event.body.kind());
        assert!(!crate::export::event(&row, |ms| ms.to_string()).to_string().contains(secret));
        assert!(!format!("{row:?}").contains(secret));
    }
    assert!(Entry::recorded(&fixtures::event(Seq::FIRST, EventBody::Unknown)).is_none());
}

#[test]
fn the_clipboard_and_tool_share_the_same_typed_blocks_even_for_large_or_negative_values() {
    let command = Command { ended: CommandEnd::TimedOut, exit_code: Some(-1), took_ms: Some(u64::MAX) };
    let blocks = vec![
        Block::Call { index: 0, class: CallKind::WriteInput },
        Block::Result { index: 1, is_error: true, denied: false, command: Some(command) },
        Block::Result { index: 2, is_error: false, denied: false, command: None },
    ];
    let mut row = Entry::new(Seq::new(5), Some(RunId::new(3)), 12, Fact::Assistant { blocks });
    row.timing = Some(protocol::event::EventTiming {
        occurred_at_ms: 8,
        clock: protocol::event::EventClock::Worker,
        replayed: true,
    });
    row.subagent = true;
    let time = |ms| format!("at-{ms}");
    let mut result = event(&row, time);
    assert_eq!(
        result,
        json!({
            "seq":5,"at":"at-12","occurred_at":"at-8","clock":"worker","run":"r3",
            "subagent":true,"replayed":true,"source":"agent","category":"tools","kind":"assistant",
            "data":{"blocks":[
                {"kind":"call","index":0,"class":"write_input"},
                {"kind":"result","index":1,"is_error":true,"denied":false,
                    "command":{"ended":"timed_out","exit_code":-1,"took_ms":u64::MAX}},
                {"kind":"result","index":2,"is_error":false,"denied":false},
            ]}
        })
    );
    let copy: Value = serde_json::from_str(&copied(&"chat".into(), &row, time)).unwrap();
    result["chat"] = json!("roundhouse://chat/chat");
    assert_eq!(copy, result);
}

#[test]
fn a_recorded_credential_request_keeps_its_kind_and_both_clocks() {
    let stored = json!({
        "type":"diagnostic",
        "fact":{"kind":"credential_requested","attempt":3,"route":"launch_cache","can_reuse":false},
    });
    let mut recorded = fixtures::event(Seq::new(5), serde_json::from_value(stored.clone()).unwrap());
    recorded.ts_ms = 100;
    recorded.timing = Some(protocol::event::EventTiming {
        occurred_at_ms: 90,
        clock: protocol::event::EventClock::Worker,
        replayed: false,
    });
    let row = Entry::recorded(&recorded).unwrap();
    let result = event(&row, |ms| format!("at-{ms}"));
    assert_eq!(result["kind"], stored["fact"]["kind"]);
    assert_eq!(result["at"], "at-100");
    assert_eq!(result["occurred_at"], "at-90");
    assert_eq!(result["clock"], "worker");
    assert_eq!(result["source"], "worker");
    assert_eq!(result["category"], "login");
    assert_eq!(result["data"], json!({"attempt":3, "route":"launch_cache", "can_reuse":false}));
}

#[test]
fn a_retry_keeps_its_sequence_and_formats_the_reset_as_a_time() {
    let failure = Fact::RequestFailed {
        failure_kind: FailureKind::SignIn,
        again: Some(Again { previous: Seq::FIRST, times: 2 }),
        resets_at_ms: Some(123),
        http_status: None,
    };
    let row = Entry::new(Seq::new(2), None, 4, failure);
    let result = event(&row, |ms| format!("at-{ms}"));
    assert_eq!(
        result["data"],
        json!({
            "failure_kind":"sign_in", "again":{"previous":1,"times":2}, "resets_at":"at-123"
        })
    );
}

#[test]
fn copying_a_failure_preserves_its_supply_reference_and_uses_the_readers_clock() {
    let fact = Fact::RequestFailed {
        failure_kind: FailureKind::Refused,
        http_status: Some(400),
        again: None,
        resets_at_ms: None,
    };
    let mut row = Entry::new(Seq::new(858), Some(RunId::new(7)), 54_000, fact);
    row.derived = Some(protocol::event::diagnostic::LoginExpiry {
        last_supply_seq: Seq::new(801),
        supplied_at_ms: 0,
        expires_at_ms: 12_000,
        refresh_interval_ms: None,
        recorded_minus_expiry_ms: 42_000,
    });
    let time = |ms| format!("local {ms}");
    let mut fields: Value = serde_json::from_str(&copied(&"chat".into(), &row, time)).unwrap();
    assert_eq!(fields["chat"], "roundhouse://chat/chat");
    assert_eq!(fields["seq"], 858);
    assert_eq!(
        fields["derived"],
        json!({
            "last_supply_seq":801,"supplied_at":"local 0","expires_at":"local 12000",
            "recorded_minus_expiry_ms":42000,
        })
    );
    fields.as_object_mut().unwrap().remove("chat");
    assert_eq!(fields, event(&row, time));
}

#[test]
fn a_window_starting_mid_message_keeps_the_original_diagnostic_block_numbers() {
    use std::sync::Arc;

    use protocol::capability::calls::Call;
    use protocol::client::reader::{Body, Document};
    use protocol::event::{EventClock, EventTiming};

    let document = Document { chat: "chat".into(), child: Some("child".into()) };
    let members: Vec<_> = [2, 3]
        .map(|member| {
            let block = fixtures::typed_call("sensitive", Call::Command(fixtures::typed_command("private")));
            let body = Body::Assistant { block: Some(block), first_index: Some(7), message_id: None, model: None };
            let mut item = fixtures::item(Seq::new(5), body);
            item.order.id.member = member;
            item.run = Some(RunId::new(3));
            item.recorded_at_ms = 12;
            item.timing = Some(EventTiming { occurred_at_ms: 8, clock: EventClock::Worker, replayed: false });
            Arc::new(item)
        })
        .into();

    let entry = Entry::from_items(&document, &members).unwrap();

    assert_eq!(entry.seq, Seq::new(5));
    assert_eq!(entry.run, Some(RunId::new(3)));
    assert_eq!(entry.at_ms, 12);
    assert_eq!(entry.timing, members[0].timing);
    assert!(entry.subagent);
    let blocks = [9, 10].map(|index| Block::Call { index, class: CallKind::Command });
    assert_eq!(entry.fact, Fact::Assistant { blocks: blocks.into() });
}
