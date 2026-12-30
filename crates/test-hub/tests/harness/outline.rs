#![cfg(test)]

use client_core::transcript_log::TranscriptLog;
use client_core::{FollowError, Hub, View};
use protocol::attachment::{Attachment, MediaType};
use protocol::event::{CompactedBy, CompactionOutcome, EventBody};
use protocol::model::{ChatId, Level, Place, PromptFrom, PromptLine, Seq, Settlement};
use protocol::prompt::Prompt;
use test_hub::events::{next_seq, subagent_started, taken, text, user_prompt};
use test_hub::{TestHub, Turn};

fn long_chat(hub: &TestHub) -> ChatId {
    let workspace = hub.workspace(&hub.project("signals"), "ledger");
    let file = Attachment { id: "a".into(), name: "a.png".into(), size_bytes: 4, media_type: MediaType::Png };
    let prompt = EventBody::UserPrompt {
        client_msg_id: None,
        prompt: Prompt::carrying("  Check\n  this", vec![file]),
        from: PromptFrom::Chat { chat: "sender".into() },
    };
    let mut child = text("child", "working");
    if let EventBody::Assistant { subagent, .. } = &mut child {
        *subagent = Some("reader".into());
    }
    let outcome = CompactionOutcome::Compacted {
        by: CompactedBy::Asked,
        before_tokens: Some(12_000),
        after_tokens: Some(300),
        summary: Some("long summary ".repeat(8_000)),
        took_ms: None,
    };
    let mut events = vec![
        prompt,
        subagent_started("reader", "explore", "Read", "Read"),
        child,
        taken(Seq::FIRST),
        user_prompt("removed"),
        EventBody::PromptDropped { prompt: Seq::new(5) },
        EventBody::AgentCompacted { asked: None, keeping: None, outcome },
    ];
    // More than one 64 KiB snapshot page, before the first event the chat subscription sends.
    for _ in 0..128 {
        let seq = next_seq(&events);
        events.extend([user_prompt(&"🛤".repeat(220)), taken(seq)]);
    }
    events.extend((0..700).map(|i| text(&format!("msg-{i}"), "more")));
    events.push(user_prompt("waiting"));
    hub.chat(&workspace, Turn::Working, events)
}

fn check(log: &TranscriptLog) {
    assert!(log.outline_ready());
    let mut prompts = log.prompt_lines();
    assert_eq!(prompts.len(), 131);
    let first = prompts.next().unwrap();
    assert_eq!(first.author(), &PromptFrom::Chat { chat: "sender".into() });
    assert_eq!((first.text(), first.files()), ("Check this", 1));
    let how = |line: &PromptLine| line.settled().and_then(|at| at.how);
    assert_eq!(how(first), Some(Settlement::Taken));
    assert_eq!(log.prompt_row(first), 2, "taken at seq 4 and place 3");
    assert_eq!(how(prompts.next().unwrap()), Some(Settlement::Dropped));
    assert_eq!(log.outline_row(Seq::new(5)), Some(4));
    assert_eq!(prompts.next().unwrap().text().chars().count(), 200);
    let waiting = prompts.last().unwrap();
    assert_eq!(how(waiting), None);
    assert_eq!(log.prompt_row(waiting), log.row_count());
    let compacted = log.compaction_lines().next().unwrap();
    assert_eq!((compacted.seq, compacted.place), (Seq::new(7), Place::new(6)));
    assert_eq!(
        (compacted.by, compacted.before_tokens, compacted.after_tokens),
        (CompactedBy::Asked, Some(12_000), Some(300))
    );
    assert_eq!(log.row_of(first.seq()), None, "no event page at this prompt");
}

#[test]
fn offscreen_prompts_and_compactions_are_listed_after_a_denied_outline_on_reconnect() {
    let hub = TestHub::new();
    let chat = long_chat(&hub);
    let following = hub.following();
    let level = Level::Chat { id: chat.clone() };
    let (asked, outlines) = flume::unbounded();
    let connect = |allowed| {
        let asked = asked.clone();
        hub.connector_allowing(move |request| {
            let outline = request.method.name == "Transcripts.outline";
            if outline {
                let _ = asked.send(());
            }
            std::future::ready(!outline || allowed)
        })(&"reader".into())
        .unwrap()
    };
    let denied = connect(false);
    let reader = Hub::caught_up_on(&denied);
    let open = reader.open_transcript(&chat, View::Own);
    let mut errors = Vec::new();
    waiting::thread::wait("refusal and transcript items", || {
        errors.extend(open.take_errors());
        !errors.is_empty() && open.read(|log| log.prompt_lines().len() > 0)
    });
    assert!(matches!(&errors[..], [FollowError::Asked(e)] if e.is_unauthorized()), "{errors:?}");
    open.read(|log| {
        assert!(!log.outline_ready(), "the loaded tail gives no prompt numbers");
        assert_eq!(log.prompt_lines().len(), 1);
        assert_eq!(log.compaction_lines().len(), 0);
    });

    let seven = connect(true);
    reader.carry_on_to(&seven);
    waiting::thread::wait("one complete outline on seven", || open.read(|log| log.prompt_lines().len() == 131));
    open.read(check);
    assert!(open.take_errors().is_empty());

    let child = reader.open_transcript(&chat, View::Subagent("reader".into()));
    waiting::thread::wait("child's event", || child.read(|log| log.loaded_events() == 1));
    assert!(child.read(|log| log.prompt_lines().len() == 0 && log.compaction_lines().len() == 0));
    waiting::thread::wait("one shared subscription to related records", || following.count(|l| *l == level) == 1);
    drop((child, open));
    waiting::thread::wait("both views to unsubscribe", || !following.any(|l| *l == level));
    assert_eq!(outlines.len(), 2, "one main outline watch per connection");
}

#[test]
fn writing_and_saved_items_arrive_while_the_outline_and_records_are_on_hold() {
    use protocol::tail::{BlockKind, Tail, TailBlock, TailMessage};

    let hub = TestHub::new();
    let chat = long_chat(&hub);
    hub.set_tail(
        &chat,
        Tail {
            messages: vec![TailMessage {
                run: None,
                message_id: "live".into(),
                subagent: None,
                blocks: vec![TailBlock {
                    thinking_form: None,
                    index: 0,
                    kind: BlockKind::Text,
                    text: "Writing".into(),
                    tool_name: None,
                }],
            }],
            ..Tail::default()
        },
    );
    let (release, waiting) = flume::bounded::<()>(1);
    let (asked, requests) = flume::bounded(1);
    let connection = hub.connector_allowing(move |request| {
        let blocked = matches!(request.method.name, "Transcripts.outline" | "Transcripts.related")
            .then(|| (waiting.clone(), asked.clone()));
        async move {
            if let Some((gate, asked)) = blocked {
                let _ = asked.try_send(());
                let _ = gate.recv_async().await;
            }
            true
        }
    })(&"reader".into())
    .unwrap();
    let reader = Hub::caught_up_on(&connection);
    let open = reader.open_transcript(&chat, View::Own);
    requests.recv_timeout(waiting::LIMIT).expect("a transcript request");
    waiting::thread::wait("writing and newest saved items before the outline", || {
        open.read(|log| {
            log.tail().messages.iter().any(|m| m.message_id.as_str() == "live")
                && log.complete()
                && log.loaded_items().len() == protocol::client::window::INITIAL_ITEMS as usize
        })
    });
    assert!(!open.read(TranscriptLog::outline_ready));
    drop(release);
    waiting::thread::wait("the outline", || open.read(TranscriptLog::outline_ready));
    open.read(check);
}
