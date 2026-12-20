use protocol::event::{EventBody, ExitReason};
use protocol::tail::Tail;

use super::*;

fn exited(session_id: &str, run: u64) -> WorkerFrame {
    let body = EventBody::AgentExited { reason: ExitReason::Requested, code: None, signal: None, stderr_tail: vec![] };
    WorkerFrame::AgentEvent {
        session_id: session_id.into(),
        run: RunId::new(run),
        body,
        raw: None,
        attachments: Vec::new(),
        seq: Some(1),
    }
}

fn writing(session_id: &str, run: u64) -> WorkerFrame {
    WorkerFrame::AgentTail { session_id: session_id.into(), run: RunId::new(run), tail: Tail::default() }
}

/// A replaced run that's still writing is sent after what its replacement said as it exited, and isn't taken for the
/// session's agent.
#[test]
fn a_session_s_agent_is_the_newest_run_its_worker_names_whatever_the_order() {
    let frames = [exited("s", 2), writing("s", 1), writing("t", 3), exited("t", 4)];

    let runs = newest_runs(&frames);

    assert_eq!(runs, HashMap::from([("s".into(), RunId::new(2)), ("t".into(), RunId::new(4))]));
}

#[tokio::test]
async fn a_worker_reconnecting_replaces_the_live_reply_even_when_it_has_stopped_writing() {
    use protocol::tail::{DeltaChange, StreamDelta};
    use protocol::worker::RunningAgent;

    use crate::hub::tests::{carried_on, flushed, hub_in, stand_in_worker, writing as live_text};
    use crate::session::{Item, LiveItem};

    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let link = stand_in_worker(&hub);
    let run = RunId::new(2);
    let live = carried_on(&hub, &link, run);
    let running = [RunningAgent {
        session_id: "s".into(),
        run,
        capabilities: Box::default(),
        unread: Some(Vec::new()),
        approvals: Some(Vec::new()),
    }];
    let old = live_text(run, "unfinished");
    let kept = live_text(run, "still writing");
    let change = DeltaChange::Thinking { index: 0, text: " more".into() };
    let delta = StreamDelta { run: Some(run), message_id: "still writing".into(), subagent: None, change };
    for (snapshot, next) in [(None, None), (None, Some(&delta)), (Some(kept), Some(&delta))] {
        live.send_item(Item::Tail { run, tail: old.clone() }).await;
        flushed(&live).await;
        assert_eq!(live.snapshot().tail, old);
        let mut following = live.subscribe();
        let mut held = Vec::new();
        if let Some(tail) = &snapshot {
            held.push(WorkerFrame::AgentTail { session_id: "s".into(), run, tail: tail.clone() });
        }
        if let Some(delta) = next {
            held.extend([writing("s", 1), writing("t", 2)]);
            held.push(WorkerFrame::AgentDelta { session_id: "s".into(), run, delta: delta.clone() });
        }
        *link.held.lock().await = Some(held);

        link.release(&hub, &running).await;
        flushed(&live).await;

        let mut expected = snapshot.unwrap_or_default();
        assert!(matches!(following.try_recv().unwrap().item, LiveItem::Rewritten));
        if let Some(delta) = next {
            expected.apply(delta);
            assert!(matches!(following.try_recv().unwrap().item, LiveItem::Delta(_)));
        }
        assert_eq!(live.snapshot().tail, expected);
        assert!(following.try_recv().is_err());
    }
}
