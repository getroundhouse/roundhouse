#![cfg(test)]

use std::time::Duration;

use client_core::session_log::{PromptState, SessionLog};
use client_core::{FollowError, Hub, View};
use protocol::attachment::{Attachment, MediaType};
use protocol::client::{ApiError, ClientRequest, ErrorCode};
use protocol::event::{CompactedBy, CompactionOutcome, EventBody};
use protocol::model::{Level, Place, PromptFrom, Seq, Session, SessionStatus};
use protocol::prompt::Prompt;
use test_hub::TestHub;
use test_hub::events::{next_seq, subagent_started, taken, text, user_prompt};

const WAIT: Duration = Duration::from_secs(5);

fn long_chat(hub: &TestHub) -> Session {
    let workspace = hub.workspace(&hub.project("signals"), "ledger");
    let file = Attachment { id: "a".into(), name: "a.png".into(), size_bytes: 4, media_type: MediaType::Png };
    let prompt = EventBody::UserPrompt {
        client_msg_id: None,
        prompt: Prompt::carrying("  Check\n  this", vec![file]),
        from: PromptFrom::Session { session: "sender".into() },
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
    // More than one 64 KiB snapshot page, before the first event the session subscription sends.
    for _ in 0..128 {
        let seq = next_seq(&events);
        events.extend([user_prompt(&"🛤".repeat(220)), taken(seq)]);
    }
    events.extend((0..700).map(|i| text(&format!("msg-{i}"), "more")));
    events.push(user_prompt("waiting"));
    let id = hub.chat(&workspace, SessionStatus::Running, events);
    hub.session(&id).unwrap()
}

fn check(log: &SessionLog) {
    assert!(log.outline_ready());
    let mut prompts = log.prompt_lines();
    assert_eq!(prompts.len(), 131);
    let first = prompts.next().unwrap();
    assert_eq!(first.author(), &PromptFrom::Session { session: "sender".into() });
    assert_eq!((first.text(), first.files()), ("Check this", 1));
    assert_eq!(log.prompt_state(first.seq()), PromptState::Taken);
    assert_eq!(log.prompt_row(first), 2, "taken at seq 4 and place 3");
    assert_eq!(log.prompt_state(Seq::new(5)), PromptState::Dropped);
    assert_eq!(log.outline_row(Seq::new(5)), Some(4));
    assert_eq!(prompts.nth(1).unwrap().text().chars().count(), 200);
    let waiting = prompts.last().unwrap();
    assert_eq!(log.prompt_state(waiting.seq()), PromptState::Waiting);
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
fn seven_reads_the_same_offscreen_lines_as_six_and_retries_a_denied_outline_on_reconnect() {
    let hub = TestHub::new();
    let session = long_chat(&hub);
    let six = Hub::caught_up_on(&hub.connect("six").unwrap());
    let open = six.open_session(&session, View::Own);
    waiting::thread::until(WAIT, "both lists on six", || open.read(|log| log.compaction_lines().len() == 1));
    open.read(check);
    drop(open);
    let legacy =
        |r: &ClientRequest| matches!(r, ClientRequest::SessionPromptList(_) | ClientRequest::SessionCompactionList(_));
    hub.wire().refuse(legacy, ApiError::new(ErrorCode::Unsupported, "no separate lists"));
    let following = hub.following();
    let chat = Level::Session { id: session.id.clone() };
    waiting::thread::until(WAIT, "six to unsubscribe", || !following.any(|level| *level == chat));
    let (asked, outlines) = flume::unbounded();
    let connect = |allowed| {
        let (asked, following, chat) = (asked.clone(), following.clone(), chat.clone());
        hub.connector_allowing(move |method| {
            let outline = method == "Transcripts.outline";
            if outline {
                let _ = asked.send(following.any(|level| *level == chat));
            }
            std::future::ready(!outline || allowed)
        })(&"reader".into())
        .unwrap()
    };
    let denied = connect(false);
    let reader = Hub::caught_up_on(&denied);
    let open = reader.open_session(&session, View::Own);
    let mut errors = Vec::new();
    waiting::thread::until(WAIT, "refusal and session events", || {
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
    waiting::thread::until(WAIT, "one complete outline on seven", || open.read(|log| log.prompt_lines().len() == 131));
    open.read(check);
    assert!(open.take_errors().is_empty());

    let child = reader.open_session(&session, View::Subagent("reader".into()));
    waiting::thread::until(WAIT, "child's event", || child.read(|log| log.loaded_events() == 1));
    assert!(child.read(|log| log.prompt_lines().len() == 0 && log.compaction_lines().len() == 0));
    drop((child, open));
    waiting::thread::until(WAIT, "both views to unsubscribe", || !following.any(|level| *level == chat));
    assert_eq!(outlines.try_iter().collect::<Vec<_>>(), [true, true], "one after subscribing on each connection");
    for method in ["session_prompt_list", "session_compaction_list"] {
        assert_eq!(hub.asked().count(method), 1, "{method} only on six");
    }
}
