//! Archiving once a turn succeeds, if the workspace has nothing left to do.

use protocol::event::{EventBody, TurnOutcome};
use protocol::model::{RunId, StoppedBy, WorkspaceStatus};
use protocol::worker::executions::{TurnEnd, TurnId, WorkerEvent};
use rrpc::{Event, SourceId};

use super::super::{Disposition, Refusal, ScheduleControl, Submission, Timing};
use super::bench::{Bench, submission, turn_end};
use crate::store::tests::{another_workspace, new_chat};
use crate::store::{ArchiveAfterTurn, Creation, FromWorker, Report, Schedule, StoreError, Submitted};

pub(super) const ANOTHER_WORKER: SourceId = SourceId { source: [9; 16], generation: [9; 16] };

/// Each chat of the workspace, with each way to ask.
const FRESH: [(&str, Timing); 4] = [("s", Timing::Now), ("s", Timing::Later), ("t", Timing::Now), ("t", Timing::Later)];

impl Bench {
    /// `s` is on the turn `a` started. Its workspace has another chat, `t`, and `u` is in another workspace.
    pub(super) async fn beside_other_chats() -> Self {
        let bench = Self::running_a().await;
        bench.store.workspace_ready(&"w".into(), "/w", &"alder".into(), "main").unwrap();
        another_workspace(&bench.store, "elsewhere");
        for (chat, workspace) in [("t", "w"), ("u", "elsewhere")] {
            bench.store.create_chat(&new_chat(chat, workspace), Creation::Seed).unwrap().unwrap();
        }
        bench
    }

    pub(super) fn submits(&self, chat: &str, id: &str, timing: Timing) -> Result<Submitted, StoreError> {
        self.store.submit_prompt(&mut Schedule::new(chat.into()), &submission(id, timing))
    }

    /// As the hub logs a prompt without the scheduler, and that the agent took it.
    fn sent_before_the_scheduler(&self, chat: &str, id: &str) {
        let Submission { id, prompt, from, .. } = submission(id, Timing::Now);
        let prompt = prompt.with_files(Vec::new());
        let sent = EventBody::UserPrompt { client_msg_id: Some(id.clone()), prompt, from };
        let prompt = self.store.append(&chat.into(), None, &sent).unwrap().event.seq;
        let named = "UPDATE events SET client_msg_id = ?1 WHERE session_id = ?2 AND seq = ?3";
        self.store.holding_writes().execute(named, (id.as_str(), chat, prompt.get().cast_signed())).unwrap();
        let taken = EventBody::PromptTaken { prompt };
        self.store.append(&chat.into(), Some(RunId::new(1)), &taken).unwrap();
    }

    pub(super) fn asks_to_archive(&self) -> Result<(), StoreError> {
        self.archive_after(1)
    }

    pub(super) fn archive_after(&self, number: u64) -> Result<(), StoreError> {
        let turn = TurnId { run: RunId::new(1), number };
        self.store.archive_request(&"s".into(), turn, false).map(drop)
    }

    fn cancels(&self) -> Result<(), StoreError> {
        let turn = TurnId { run: RunId::new(1), number: 1 };
        self.store.archive_request(&"s".into(), turn, true).map(drop)
    }

    /// What the worker says next of the chat.
    pub(super) fn next(&self, chat: &str, value: WorkerEvent) -> Event<WorkerEvent, u64> {
        let read = self.store.saved_schedule(&chat.into()).unwrap().cursor;
        let (source, read) = read.map_or((ANOTHER_WORKER, 0), |cursor| (cursor.source, cursor.through));
        Event { method: "Executions.events".to_owned(), source, position: read + 1, value }
    }

    /// Nothing if the hub couldn't save it.
    pub(super) fn records(
        &self,
        chat: &str,
        event: &Event<WorkerEvent, u64>,
    ) -> Option<(Report, Option<ArchiveAfterTurn>)> {
        let mut schedule = Schedule::new(chat.into());
        let report = self.store.record_worker_event(&mut schedule, event, FromWorker::default()).ok()?;
        Some((report, schedule.take_committed().and_then(|committed| committed.archive)))
    }

    pub(super) fn succeeds(&self) -> Option<ArchiveAfterTurn> {
        self.succeeds_on(1)
    }

    pub(super) fn succeeds_on(&self, number: u64) -> Option<ArchiveAfterTurn> {
        let turn = TurnId { run: RunId::new(1), number };
        let event = WorkerEvent::TurnEnded { turn, end: Box::new(success()) };
        self.records("s", &self.next("s", event)).unwrap().1
    }

    pub(super) fn workspace(&self) -> WorkspaceStatus {
        self.store.get_workspace(&"w".into()).unwrap().status
    }
}

pub(super) fn success() -> TurnEnd {
    turn_end(TurnOutcome::Success, vec![])
}

pub(super) fn succeeded(end: TurnEnd) -> WorkerEvent {
    WorkerEvent::TurnEnded { turn: TurnId { run: RunId::new(1), number: 1 }, end: Box::new(end) }
}

#[tokio::test]
async fn a_workspace_with_nothing_waiting_is_claimed_and_then_takes_no_prompt() {
    let bench = Bench::beside_other_chats().await;
    bench.submits("u", "b", Timing::Later).unwrap();
    bench.asks_to_archive().unwrap();
    bench.submits("u", "c", Timing::Now).unwrap();

    assert!(matches!(bench.succeeds(), Some(ArchiveAfterTurn::Claimed(_))));
    assert_eq!(bench.workspace(), WorkspaceStatus::Archiving);
    for (chat, timing) in FRESH {
        assert!(matches!(bench.submits(chat, "d", timing), Err(StoreError::Refused(Refusal::WorkspaceNotOpen))));
        assert_eq!(bench.store.scheduled_prompt(&chat.into(), &"d".into()), None);
    }
}

#[tokio::test]
async fn a_prompt_waiting_in_either_chat_refuses_the_archive() {
    for (chat, timing) in FRESH {
        let bench = Bench::beside_other_chats().await;
        bench.submits(chat, "b", timing).unwrap();

        assert!(matches!(bench.asks_to_archive(), Err(StoreError::ArchiveBlocked(_))), "{chat} {timing:?}");
        let bench = bench.restart_the_hub().await;
        assert!(matches!(bench.asks_to_archive(), Err(StoreError::ArchiveBlocked(_))), "{chat} {timing:?}");
        assert!(bench.succeeds().is_none());
        assert_eq!(bench.workspace(), WorkspaceStatus::Ready);
    }
}

#[tokio::test]
async fn a_prompt_still_waiting_when_the_turn_ends_blocks_the_archive() {
    for (chat, timing) in FRESH {
        let bench = Bench::beside_other_chats().await;
        bench.asks_to_archive().unwrap();
        bench.submits(chat, "b", timing).unwrap();

        assert!(matches!(bench.succeeds(), Some(ArchiveAfterTurn::Blocked(_))), "{chat} {timing:?}");
        assert_eq!(bench.workspace(), WorkspaceStatus::Ready);
    }
}

#[tokio::test]
async fn an_agent_can_cancel_the_archive_it_asked_for_and_ask_again() {
    let bench = Bench::beside_other_chats().await;
    bench.asks_to_archive().unwrap();

    bench.cancels().unwrap();
    assert!(matches!(bench.cancels(), Err(StoreError::ArchiveBlocked(_))));
    bench.asks_to_archive().unwrap();
    bench.cancels().unwrap();

    assert_eq!(bench.succeeds(), None);
    assert_eq!(bench.workspace(), WorkspaceStatus::Ready);
}

#[tokio::test]
async fn a_repeated_or_refused_prompt_leaves_the_archive_to_happen() {
    let bench = Bench::beside_other_chats().await;
    bench.asks_to_archive().unwrap();

    for timing in [Timing::Now, Timing::Later] {
        bench.submits("s", "a", timing).unwrap();
    }
    bench.store.send_prompt_now(&mut Schedule::new("s".into()), &"a".into()).unwrap();
    bench.store.change_closed(&mut Schedule::new("t".into()), true, false).unwrap();
    assert!(matches!(bench.submits("t", "b", Timing::Later), Err(StoreError::Refused(Refusal::ChatClosed))));

    assert!(matches!(bench.succeeds(), Some(ArchiveAfterTurn::Claimed(_))));
}

#[tokio::test]
async fn a_prompt_sent_before_the_scheduler_changes_nothing_when_its_sent_again() {
    let bench = Bench::beside_other_chats().await;
    bench.sent_before_the_scheduler("t", "old");
    bench.store.stop_chat(&mut Schedule::new("t".into()), StoppedBy::Person, false).unwrap();
    bench.asks_to_archive().unwrap();
    let kept = || {
        let chat = "t".into();
        (bench.store.saved_schedule(&chat).unwrap(), bench.store.chat(&chat).unwrap())
    };
    let before = kept();
    assert_eq!(before.0.control, ScheduleControl::Stopped);

    for timing in [Timing::Now, Timing::Later] {
        bench.submits("t", "old", timing).unwrap();
        assert_eq!(kept(), before, "{timing:?}");
    }
    bench.submits("u", "old", Timing::Now).unwrap();
    let elsewhere = bench.store.scheduled_prompt(&"u".into(), &"old".into()).unwrap();
    assert_eq!(elsewhere.disposition, Disposition::Pending, "each chat has its own IDs");

    assert!(matches!(bench.succeeds(), Some(ArchiveAfterTurn::Claimed(_))));
}

#[tokio::test]
async fn after_a_steer_the_agent_can_keep_or_cancel_its_request() {
    for cancel in [false, true] {
        let bench = Bench::beside_other_chats().await;
        bench.asks_to_archive().unwrap();
        bench.submits("s", "b", Timing::Now).unwrap();
        let accepted = WorkerEvent::PromptAccepted { prompt: "b".into(), run: RunId::new(1) };
        assert_eq!(bench.records("s", &bench.next("s", accepted)), Some((Report::Recorded, None)));

        if cancel {
            bench.cancels().unwrap();
            assert_eq!(bench.succeeds(), None);
            assert_eq!(bench.workspace(), WorkspaceStatus::Ready);
        } else {
            assert!(matches!(bench.succeeds(), Some(ArchiveAfterTurn::Claimed(_))));
        }
    }
}
