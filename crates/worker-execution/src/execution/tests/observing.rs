#![cfg(test)]
//! Disconnect before or after reading the outstanding commands. The next connection must see the exact unread
//! events and what remains outstanding, even if the worker answered while the hub was away.

use std::future::ready;
use std::sync::Arc;

use proptest::collection::vec;
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};
use protocol::model::{AttachmentId, ChatId, RunId};
use protocol::prompt::Prompt;
use protocol::worker::executions::{
    ControlRequest, Executions, FilePart, LiveOutput, LiveUpdate, PromptDelivery, PromptFailure, StopRequest,
    WorkerEvent,
};
use rrpc::{Context, Cursor, Error, EventFeed, Feed, HandlerResult};
use test_worker::ExecutionsLink;
use waiting::task::for_signal;

use super::harness::{launching, selection};
use super::serving::Hub;
use crate::execution::lane::{Command, Lane, Takes};
use crate::execution::reports::Reports;
use crate::execution::{Connection, Delivery, Launch, NotAdmitted};

/// One connection's end of the stream. Commands go straight to the chat.
struct Served(Arc<Reports>, Connection);

impl Executions for Served {
    fn events(&self, cx: Context, _: ChatId) -> impl Future<Output = rrpc::Result<EventFeed<WorkerEvent, u64>>> + Send {
        ready(self.0.open(self.1.number(), &cx))
    }

    fn deliver(&self, _: Context, _: ChatId, _: PromptDelivery) -> impl Future<Output = HandlerResult<()>> + Send {
        ready(Err(Error::Unsupported))
    }

    fn stop(&self, _: Context, _: ChatId, _: StopRequest) -> impl Future<Output = HandlerResult<()>> + Send {
        ready(Err(Error::Unsupported))
    }

    fn control(&self, _: Context, _: ChatId, _: ControlRequest) -> impl Future<Output = HandlerResult<()>> + Send {
        ready(Err(Error::Unsupported))
    }

    fn output(&self, _: Context, _: ChatId) -> impl Future<Output = rrpc::Result<Feed<LiveOutput, LiveUpdate>>> + Send {
        ready(Err(Error::Unsupported))
    }

    fn file(
        &self,
        _: Context,
        _: ChatId,
        _: AttachmentId,
        _: u64,
    ) -> impl Future<Output = HandlerResult<FilePart>> + Send {
        ready(Err(Error::Unsupported))
    }
}

fn delivery(id: &str) -> Delivery {
    let handoff = agents::testing::handoff(id, Prompt::new("x"));
    let launch = Launch::new(RunId::new(1), selection(), |_, _, _| Box::pin(std::future::pending()));
    Delivery { handoff, compaction: None, launch: launching(launch) }
}

async fn reconnect(lane: &Arc<Lane>, reports: &Arc<Reports>, saved: Option<Cursor>) -> Hub {
    let link = Arc::new(ExecutionsLink::to(Served(Arc::clone(reports), lane.connect())));
    Hub::open(&link, &"s".into(), saved).await
}

proptest! {
    #![proptest_config(Config { rng_seed: RngSeed::Fixed(1), failure_persistence: None, cases: 200, ..Config::default() })]

    #[test]
    fn a_reconnect_sees_each_command_outstanding_until_its_answer_is_published(
        attempts in vec((0..3_u8, proptest::option::of(any::<bool>()), any::<bool>()), 1..12)
    ) {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_time().start_paused(true).build().unwrap();
        runtime.block_on(async {
            let lane = Lane::new();
            let reports = Arc::new(Reports::new("s".into(), Arc::clone(&lane)));
            let mut saved = None;
            let mut id = 0;
            for (outcome, stop, read_first) in attempts {
                let name = format!("p{id}");
                let prompt = protocol::model::ClientMessageId::from(name.as_str());
                let connection = lane.connect();
                // Retrying before publication joins the first attempt. Only a Stop can queue behind it.
                for _ in 0..2 {
                    connection.deliver(delivery(&name)).unwrap();
                    assert_eq!(connection.deliver(delivery("other")), Err(NotAdmitted::Busy));
                    if stop.is_some() {
                        connection.stop().unwrap();
                    }
                }
                let mut hub = reconnect(&lane, &reports, saved).await;
                assert_eq!(connection.deliver(delivery(&name)), Err(NotAdmitted::Superseded));
                assert_eq!(connection.stop(), Err(NotAdmitted::Superseded));
                let outstanding = WorkerEvent::Outstanding { prompt: Some(prompt.clone()), stop: stop.is_some(), control: None };
                let mut expected = Vec::new();
                if read_first {
                    assert_eq!(hub.catch_up().await, [outstanding]);
                    saved = Some(hub.cursor());
                } else {
                    expected.push(outstanding);
                }
                drop(hub);

                let command = for_signal("the admitted prompt", lane.next(false)).await;
                let Some(Command::Deliver(given)) = command else { panic!("expected a prompt") };
                assert_eq!(given.handoff.id, prompt);
                let answer = match outcome {
                    0 => WorkerEvent::PromptBlocked { prompt },
                    1 => WorkerEvent::PromptAccepted { prompt, run: RunId::new(1) },
                    _ => WorkerEvent::PromptFailed { prompt, failure: PromptFailure::Unconfirmed(String::new()) },
                };
                id += usize::from(outcome != 0);
                assert!(!reports.publish(answer.clone(), Vec::new(), false));
                expected.push(answer);
                if let Some(failed) = stop {
                    let command = for_signal("the admitted Stop", lane.next(false)).await;
                    assert!(matches!(command, Some(Command::Stop(StopRequest::Work))));
                    lane.finish_stop(StopRequest::Work);
                    drop(reconnect(&lane, &reports, saved).await);
                    expected.push(WorkerEvent::Outstanding { prompt: None, stop: true, control: None });
                    let result = if failed {
                        WorkerEvent::StopFailed { cause: String::new() }
                    } else {
                        WorkerEvent::Stopped
                    };
                    assert!(!reports.publish(result.clone(), Vec::new(), false));
                    expected.push(result);
                }
                expected.push(WorkerEvent::Outstanding { prompt: None, stop: false, control: None });
                let mut hub = reconnect(&lane, &reports, saved).await;
                assert_eq!(hub.catch_up().await, expected);
                saved = Some(hub.cursor());
            }
            lane.takes_only(Takes::Stops);
            assert!(lane.next(false).await.is_none());
        });
    }
}

#[tokio::test]
async fn oversized_output_leaves_room_for_acceptance_exit_and_stop_across_reconnects() {
    use protocol::worker::executions::{MAX_PROMPT_ID_BYTES, RunExit};

    let lane = Lane::new();
    let reports = Arc::new(Reports::new("s".into(), Arc::clone(&lane)));
    let prompt = "p".repeat(MAX_PROMPT_ID_BYTES);
    let run = RunId::new(1);
    let connection = lane.connect();
    connection.deliver(delivery(&prompt)).unwrap();
    connection.stop().unwrap();
    let oversized = WorkerEvent::Said {
        run,
        said: Box::new(protocol::worker::executions::Said {
            body: protocol::fixtures::events::text("m", &"x".repeat(9 << 20)),
            timing: None,
            raw: None,
            files: Vec::new(),
        }),
    };
    assert!(reports.publish(oversized, Vec::new(), false));
    let accepted = WorkerEvent::PromptAccepted { prompt: prompt.as_str().into(), run };
    assert!(reports.publish(accepted.clone(), Vec::new(), true));
    for _ in 0..20 {
        drop(reconnect(&lane, &reports, None).await);
    }
    let exit = RunExit { code: Some(1), signal: None, stderr_tail: vec!["x".repeat(1 << 20)], stopped_work: false };
    let exited = |exit| WorkerEvent::RunExited { run, requested: true, during_a_turn: true, exit };
    assert!(reports.publish(exited(exit), Vec::new(), true));
    lane.finish_stop(StopRequest::Work);
    assert!(reports.publish(WorkerEvent::Stopped, Vec::new(), true));
    let mut hub = reconnect(&lane, &reports, None).await;
    assert_eq!(
        hub.catch_up().await,
        [
            WorkerEvent::OutputLost,
            accepted,
            WorkerEvent::Outstanding { prompt: None, stop: true, control: None },
            exited(RunExit { code: Some(1), signal: None, stderr_tail: vec![], stopped_work: false }),
            WorkerEvent::Stopped,
            WorkerEvent::Outstanding { prompt: None, stop: false, control: None },
        ]
    );
}

#[tokio::test]
async fn a_file_survives_a_retry_without_the_raw_line_until_the_hub_records_the_event() {
    use protocol::attachment::{AttachmentBytes, NewAttachment};
    use protocol::fixtures::{events, image};
    use protocol::worker::executions::Said;

    let lane = Lane::new();
    let reports = Arc::new(Reports::new("s".into(), Arc::clone(&lane)));
    let body = events::images("call", vec![image("a")]);
    let said = Said { body, timing: None, raw: Some("x".repeat(9 << 20)), files: Vec::new() };
    let event = WorkerEvent::Said { run: RunId::new(1), said: Box::new(said) };
    let file = NewAttachment { attachment: image("a"), data: AttachmentBytes::new(vec![1]) };
    assert!(!reports.publish(event, vec![file], false));

    let mut hub = reconnect(&lane, &reports, None).await;
    hub.wait_for_record().await;
    let part = || reports.files.lock().part(&"a".into(), 0);
    assert!(part() == FilePart::Bytes(vec![1]));
    let WorkerEvent::Said { said, .. } = hub.next().await else { panic!("expected the tool result") };
    assert_eq!(said.files, [image("a")]);
    assert!(said.raw.is_none());
    waiting::task::wait("the worker to release the recorded file", || part() == FilePart::Gone).await;
}
