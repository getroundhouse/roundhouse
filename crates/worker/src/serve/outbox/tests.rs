use protocol::capability::Report;
use protocol::capability::output::{CoverLine, CoverWait};
use protocol::event::{EventBody, ExitReason};
use protocol::model::RunId;
use protocol::tail::{DeltaChange, StreamDelta};

use super::*;

fn limits() -> WorkerFrame {
    let report = Report::AccountLimits { limits: Vec::new(), complete: false, gone: Vec::new() };
    WorkerFrame::AgentReport { session_id: "s".into(), run: RunId::new(1), report, seq: None, timing: None }
}

fn delta() -> WorkerFrame {
    let change = DeltaChange::Text { index: 0, text: "hi".into() };
    let delta = StreamDelta { run: None, message_id: "m".into(), subagent: None, change };
    WorkerFrame::AgentDelta { session_id: "s".into(), run: RunId::new(1), delta }
}

/// Thinking in message `m{run}`.
fn thinking(run: u64, text: &str) -> WorkerFrame {
    let change = DeltaChange::Thinking { index: 0, text: text.into() };
    let delta = StreamDelta { run: None, message_id: format!("m{run}").into(), subagent: None, change };
    WorkerFrame::AgentDelta { session_id: "s".into(), run: RunId::new(run), delta }
}

fn finished() -> WorkerFrame {
    let body = EventBody::Assistant {
        message_id: Some("m1".into()),
        subagent: None,
        model: None,
        blocks: Vec::new(),
        first_index: None,
    };
    WorkerFrame::AgentEvent {
        session_id: "s".into(),
        run: RunId::new(1),
        body,
        raw: None,
        attachments: Vec::new(),
        seq: None,
        timing: None,
    }
}

fn exited(run: u64) -> WorkerFrame {
    let body = EventBody::AgentExited { reason: ExitReason::Requested, code: None, signal: None, stderr_tail: vec![] };
    WorkerFrame::AgentEvent {
        session_id: "s".into(),
        run: RunId::new(run),
        body,
        raw: None,
        attachments: Vec::new(),
        seq: None,
        timing: None,
    }
}

/// The runs something is being written by, and what, in the order sent.
fn being_written(frames: &[Arc<WorkerFrame>]) -> Vec<(u64, String)> {
    let written = |frame: &Arc<WorkerFrame>| {
        let WorkerFrame::AgentTail { run, tail, .. } = frame.as_ref() else { return None };
        let text = tail.messages.iter().flat_map(|m| &m.blocks).map(|b| b.text.as_str()).collect();
        Some((run.get(), text))
    };
    frames.iter().filter_map(written).collect()
}

fn number(frame: &WorkerFrame) -> Option<u64> {
    if let WorkerFrame::AgentReport { seq, .. } = frame { *seq } else { None }
}

fn sent(hub: &mut mpsc::Receiver<Outgoing>) -> Vec<Arc<WorkerFrame>> {
    std::iter::from_fn(|| hub.try_recv().ok().map(|sent| sent.frame)).collect()
}

#[tokio::test]
async fn only_for_a_hub_that_asked_is_what_it_records_numbered_and_kept() {
    let outbox = Outbox::default();
    let (first, mut first_hub) = mpsc::channel(8);
    outbox.attach(first, false).await;
    outbox.send(limits()).await;
    let (second, mut second_hub) = mpsc::channel(8);
    outbox.attach(second, true).await;
    outbox.send(limits()).await;
    outbox.send(delta()).await;
    outbox.send(limits()).await;

    assert_eq!(sent(&mut first_hub).iter().map(|f| number(f)).collect::<Vec<_>>(), [None]);
    let numbers: Vec<_> = sent(&mut second_hub).iter().map(|f| number(f)).collect();
    assert_eq!(numbers, [Some(1), None, Some(2)], "numbered from the first hub that asked, but for the delta");
    let (third, mut third_hub) = mpsc::channel(8);
    outbox.attach(third, true).await;
    let numbers: Vec<_> = sent(&mut third_hub).iter().map(|f| number(f)).collect();
    assert_eq!(numbers, [Some(1), Some(2), None], "and what the delta wrote, which nothing has finished");
}

#[tokio::test]
async fn the_next_hub_gets_what_the_last_didnt_record_before_anything_new() {
    let outbox = Outbox::default();
    let (first, _gone) = mpsc::channel(8);
    outbox.attach(first, true).await;
    for _ in 0..3 {
        outbox.send(limits()).await;
    }
    outbox.received(1).await;
    outbox.detach().await;
    outbox.send(limits()).await;

    let (next, mut next_hub) = mpsc::channel(8);
    outbox.attach(next, true).await;
    outbox.send(limits()).await;

    let numbers: Vec<_> = sent(&mut next_hub).iter().map(|f| number(f)).collect();
    assert_eq!(numbers, [Some(2), Some(3), Some(4), Some(5)]);
}

#[tokio::test]
async fn a_frame_sent_with_no_hub_connected_waits_for_the_next_one() {
    let outbox = Outbox::default();
    let (gone, gone_hub) = mpsc::channel(8);
    outbox.attach(gone, true).await;
    drop(gone_hub);
    outbox.send(limits()).await;
    outbox.send(limits()).await;

    let (next, mut next_hub) = mpsc::channel(8);
    outbox.attach(next, true).await;

    assert_eq!(sent(&mut next_hub).len(), 2, "the hub that went missed both");
}

#[tokio::test]
async fn the_next_hub_gets_what_an_agent_is_writing_after_what_was_kept_and_before_anything_new() {
    let outbox = Outbox::default();
    let (first, _gone) = mpsc::channel(8);
    outbox.attach(first, true).await;
    outbox.send(thinking(1, "Reading ")).await;
    outbox.send(limits()).await;
    outbox.detach().await;
    outbox.send(thinking(1, "the code")).await;

    let (next, mut next_hub) = mpsc::channel(8);
    outbox.attach(next, true).await;
    outbox.send(thinking(1, ", then")).await;

    let sent = sent(&mut next_hub);
    assert_eq!(sent.iter().map(|f| number(f)).collect::<Vec<_>>(), [Some(1), None, None], "{sent:#?}");
    assert_eq!(being_written(&sent), [(1, "Reading the code".to_string())], "with what was written with no hub there");
    assert!(matches!(sent[2].as_ref(), WorkerFrame::AgentDelta { .. }), "{sent:#?}");
}

#[tokio::test]
async fn a_hub_hears_of_each_run_still_writing_and_of_no_message_that_s_finished() {
    let outbox = Outbox::default();
    outbox.send(thinking(1, "done")).await;
    outbox.send(finished()).await;
    let (first, mut first_hub) = mpsc::channel(8);
    outbox.attach(first, true).await;
    outbox.send(thinking(1, "old")).await;
    outbox.send(thinking(2, "new")).await;

    let (next, mut next_hub) = mpsc::channel(8);
    outbox.attach(next, true).await;

    assert!(being_written(&sent(&mut first_hub)).is_empty(), "the finished message is the event's now");
    let written = being_written(&sent(&mut next_hub));
    assert_eq!(written, [(1, "old".to_string()), (2, "new".to_string())], "a replaced run's message isn't over yet");
}

#[tokio::test]
async fn nothing_is_kept_of_a_session_once_its_message_finishes_or_its_agent_exits() {
    let outbox = Outbox::default();
    let kept_of_any = async || !outbox.0.lock().await.writing.0.is_empty();

    outbox.send(thinking(1, "done")).await;
    outbox.send(finished()).await;
    let after_finishing = kept_of_any().await;
    outbox.send(thinking(1, "cut off")).await;
    let while_writing = kept_of_any().await;
    outbox.send(exited(1)).await;

    assert!(!after_finishing);
    assert!(while_writing);
    assert!(!kept_of_any().await, "the agent took what it was writing with it");
}

fn cover(report: Report) -> WorkerFrame {
    WorkerFrame::AgentReport { session_id: "s".into(), run: RunId::new(1), report, seq: None, timing: None }
}

async fn handed_over(outbox: &Outbox) -> Option<CoverLine> {
    let (hub, mut hub_hears) = mpsc::channel(8);
    outbox.attach(hub, true).await;
    let said = sent(&mut hub_hears).iter().find_map(|frame| {
        let WorkerFrame::AgentTail { tail, .. } = frame.as_ref() else { return None };
        tail.covering.as_ref().map(|covering| covering.line.clone())
    });
    outbox.detach().await;
    said
}

#[tokio::test]
async fn a_hub_that_connects_has_the_line_said_for_the_agent_until_its_wait_closes() {
    let outbox = Outbox::default();
    let line = CoverLine { wait: CoverWait(1), number: 2, text: "Hold on.".into() };

    outbox.send(cover(Report::Covering(line.clone()))).await;
    let while_open = handed_over(&outbox).await;
    outbox.send(cover(Report::Covered { wait: CoverWait(1) })).await;

    assert_eq!(while_open, Some(line));
    assert_eq!(handed_over(&outbox).await, None);
    assert!(outbox.0.lock().await.writing.0.is_empty(), "nothing is kept of it");
}

/// A terminal's pictures go only to the hub that watches it, and the room each held is let go of either way.
#[tokio::test]
async fn what_is_for_one_hub_goes_to_no_other() {
    let outbox = Outbox::default();
    // One for each frame, since one held in a channel nothing reads holds its room.
    let room = Arc::new(tokio::sync::Semaphore::new(3));
    // Any frame, as a terminal's picture is, that isn't numbered or kept.
    let frame = || WorkerFrame::Terminal {
        terminal: "t".into(),
        update: protocol::terminal::TerminalUpdate::Exited(protocol::terminal::TerminalExit { code: None }),
    };
    let (first, mut first_hub) = mpsc::channel(8);
    outbox.attach(first, true).await;
    let watched = outbox.connection().await.unwrap();

    let to_first = outbox.send_to(watched, frame(), room.clone().acquire_owned().await.unwrap()).await;
    outbox.detach().await;
    let with_none = outbox.send_to(watched, frame(), room.clone().acquire_owned().await.unwrap()).await;
    let (next, mut next_hub) = mpsc::channel(8);
    outbox.attach(next, true).await;
    let to_next = outbox.send_to(watched, frame(), room.clone().acquire_owned().await.unwrap()).await;

    assert_eq!((to_first, with_none, to_next), (true, false, false));
    assert_ne!(outbox.connection().await, Some(watched));
    assert_eq!((sent(&mut first_hub).len(), sent(&mut next_hub).len()), (1, 0));
    assert_eq!(room.available_permits(), 3, "a frame read, or not sent, holds no room");
}

#[tokio::test]
async fn only_the_backlog_is_replayed_and_its_first_observation_survives_reconnects() {
    use protocol::event::{EventClock, EventTiming};
    let at = |mut frame, occurred_at_ms| {
        let time = EventTiming { occurred_at_ms, clock: EventClock::Worker, replayed: false };
        let (WorkerFrame::AgentEvent { timing, .. } | WorkerFrame::AgentReport { timing, .. }) = &mut frame else {
            panic!()
        };
        *timing = Some(time);
        frame
    };
    let observations = |frames: &[Arc<WorkerFrame>]| {
        frames
            .iter()
            .map(|frame| {
                let (WorkerFrame::AgentEvent { timing: Some(time), .. }
                | WorkerFrame::AgentReport { timing: Some(time), .. }) = frame.as_ref()
                else {
                    panic!()
                };
                (time.occurred_at_ms, time.replayed)
            })
            .collect::<Vec<_>>()
    };
    let outbox = Outbox::default();
    let (first, mut link) = mpsc::channel(8);
    outbox.attach(first, true).await;
    outbox.send(at(limits(), 10)).await;
    let live = sent(&mut link);
    outbox.detach().await;
    outbox.send(at(finished(), 20)).await;

    let (next, mut link) = mpsc::channel(8);
    outbox.attach(next, true).await;
    outbox.send(at(finished(), 30)).await;
    assert_eq!(observations(&live), [(10, false)]);
    assert_eq!(observations(&sent(&mut link)), [(10, true), (20, true), (30, false)]);
    outbox.received(1).await;

    let (again, mut link) = mpsc::channel(8);
    outbox.attach(again, true).await;
    assert_eq!(observations(&sent(&mut link)), [(20, true), (30, true)]);
}
