//! What one worker event leaves in the chat's log and record.

use hub_scheduling::testing::{idle, run, running, starting, submission};
use protocol::capability::output::TodoList;
use protocol::capability::turns::{Goal, GoalStatus, OwnTurn};
use protocol::capability::{Capabilities, Claimed, Report as AgentReport};
use protocol::event::diagnostic::{LoginSource, SuppliedLogin};
use protocol::event::{
    AgentTask, EndedTask, EventBody, EventClock, EventTiming, ExitReason, NoticeLevel, TaskKind, TaskOutcome,
    TurnOutcome,
};
use protocol::fixtures::events::text;
use protocol::fixtures::{approval_request, plan_mode, pull_request_wait, to_run};
use protocol::model::{ApprovalId, ChatId, EndedWait, FollowEnd, FollowEnded, FollowUntil, RunId, Seq, Watching};
use protocol::worker::executions::{AgentRun, Execution, Foreground, PromptFailure, RunExit, Said, WorkerEvent};
use rrpc::{Event, SourceId};

use super::super::super::Store;
use super::super::super::tests::{store_with_chat, turn_ended};
use super::super::{FromWorker, Report, RunLaunch, Schedule};
use crate::scheduling::{Failure, ScheduleControl, Timing};

const SOURCE: SourceId = SourceId { source: [1; 16], generation: [1; 16] };

fn id() -> ChatId {
    "s".into()
}

fn event(position: u64, value: WorkerEvent) -> Event<WorkerEvent, u64> {
    Event { method: String::new(), source: SOURCE, position, value }
}

fn said(body: EventBody) -> Said {
    Said { body, timing: None, raw: None, files: Vec::new() }
}

fn asks(id: &str) -> EventBody {
    approval_request(id, to_run("ls")).into()
}

fn exited(run: u64) -> WorkerEvent {
    let exit = RunExit::default();
    WorkerEvent::RunExited { run: RunId::new(run), requested: false, during_a_turn: false, exit }
}

/// Run 2, in place of the first.
fn replacement() -> Execution {
    Execution { run: Some(AgentRun { id: RunId::new(2), ..run() }), ..running() }
}

/// A chat whose worker's events are recorded one after another.
struct Recorded {
    store: Store,
    chat: Schedule,
    position: u64,
    _dir: tempfile::TempDir,
}

impl Recorded {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_chat(dir.path());
        Self { store, chat: Schedule::new(id()), position: 0, _dir: dir }
    }

    fn mid_turn() -> Self {
        let mut chat = Self::new();
        chat.runs(running());
        chat
    }

    fn records(&mut self, value: WorkerEvent) {
        self.records_from(value, FromWorker::default());
    }

    fn records_from(&mut self, value: WorkerEvent, connected: FromWorker<'_>) {
        self.position += 1;
        let event = event(self.position, value);
        assert_eq!(self.store.record_worker_event(&mut self.chat, &event, connected).unwrap(), Report::Recorded);
    }

    fn runs(&mut self, execution: Execution) {
        self.records(WorkerEvent::ExecutionChanged(Box::new(execution)));
    }

    fn says(&mut self, run: u64, body: impl Into<EventBody>) {
        self.records(WorkerEvent::Said { run: RunId::new(run), said: Box::new(said(body.into())) });
    }

    fn log(&self) -> Vec<EventBody> {
        let events = self.store.read_events(&id(), Seq::FIRST, 100, u64::MAX, false).unwrap();
        events.into_iter().map(|event| event.body).collect()
    }

    fn open(&self) -> Vec<ApprovalId> {
        self.store.open_approvals(&id()).unwrap()
    }
}

#[test]
fn an_approval_closes_with_the_run_that_asked_and_one_asked_too_late_never_opens() {
    let mut chat = Recorded::mid_turn();
    chat.says(1, asks("first"));
    assert_eq!(chat.open(), ["first".into()]);

    chat.runs(replacement());
    chat.says(1, asks("too late"));
    chat.says(2, asks("second"));
    assert_eq!(chat.open(), ["first".into(), "second".into()], "the first run can still say how its own went");
    chat.records(exited(1));
    assert_eq!(chat.open(), ["second".into()]);

    chat.store.worker_lost(&mut chat.chat).unwrap();
    assert_eq!(chat.open(), []);
    let logged = chat.log();
    chat.store.worker_lost(&mut chat.chat).unwrap();
    assert_eq!(chat.log(), logged, "losing it again says nothing more");
}

#[test]
fn an_exit_that_stopped_background_work_interrupts_the_chat_though_none_is_listed() {
    for (stopped_work, control) in [
        (false, ScheduleControl::Active),
        (true, ScheduleControl::Failed { why: Failure::Exit { code: None, signal: None } }),
    ] {
        let mut chat = Recorded::new();
        chat.runs(idle());
        let exit = RunExit { stopped_work, ..RunExit::default() };
        chat.records(WorkerEvent::RunExited { run: RunId::new(1), requested: false, during_a_turn: false, exit });
        assert_eq!(chat.store.saved_schedule(&id()).unwrap().control, control);
    }
}

#[test]
fn the_chat_takes_the_mode_its_current_run_says() {
    let mut chat = Recorded::mid_turn();
    let before = chat.store.saved_schedule(&id()).unwrap().mode;
    chat.runs(replacement());

    chat.says(1, EventBody::AgentMode { mode: plan_mode(), from: None });
    assert_eq!(chat.store.saved_schedule(&id()).unwrap().mode, before, "a replaced run's");

    chat.says(2, EventBody::AgentMode { mode: plan_mode(), from: None });
    let saved = chat.store.saved_schedule(&id()).unwrap();
    let runs_in = saved.execution.and_then(|execution| execution.run).map(|run| run.mode);
    assert_eq!((saved.mode, runs_in), (plan_mode(), Some(plan_mode())));
}

#[test]
fn a_run_starts_once_in_the_log_with_what_the_hub_launched_it_with() {
    let mut chat = Recorded::new();
    chat.runs(starting());
    assert_eq!(chat.log(), [], "it has yet to start");
    let login = Some(SuppliedLogin { source: LoginSource::Machine, expires_at_ms: None });
    let launched = RunLaunch { run: RunId::new(1), resumed: true, login };
    let from = FromWorker { launched: Some(&launched), build: Some("a build"), ..FromWorker::default() };
    chat.records_from(WorkerEvent::ExecutionChanged(Box::new(running())), from);
    chat.runs(idle());
    chat.runs(running());

    let capabilities = run().capabilities.map(Box::new);
    let build = Some("a build".to_owned());
    let started = EventBody::AgentStarted { login, pid: 1, resumed: true, build, previous_build: None, capabilities };
    assert_eq!(chat.log(), [started]);
}

/// The agent heard only the tool's answer, so a wait it names by its call carries what the hub keeps of it. Any other
/// kind of task, and a wait the hub has no record of, carry none.
#[test]
fn a_turn_the_agent_started_by_itself_carries_the_hubs_record_of_each_wait_that_ended() {
    let ended = |id: &str, kind, call: &str| {
        let task = AgentTask { call: Some(call.into()), ..AgentTask::new(id, kind) };
        EndedTask { task, outcome: TaskOutcome::Finished, wait: None }
    };
    let mut chat = Recorded::mid_turn();
    let ended_at = FollowEnded { at_ms: 2, how: FollowEnd::ChecksPassed };
    let wait = chat.store.start_follow(&pull_request_wait("toolu_w")).unwrap();
    chat.store.end_follow(&id(), &wait.id, ended_at).unwrap();
    let watching = Watching::Branch { number: 9, until: FollowUntil::Merged };
    let mut command = ended("b2", TaskKind::Command, "toolu_w");
    command.wait = Some(EndedWait { id: "made-up".into(), watching, ended: None });
    let heard = vec![ended("k1", TaskKind::Wait, "toolu_w"), command, ended("k3", TaskKind::Wait, "toolu_elsewhere")];

    chat.says(1, EventBody::OwnTurn(OwnTurn::TaskEnded { ended: heard }));

    let Some(EventBody::OwnTurn(OwnTurn::TaskEnded { ended })) = chat.log().pop() else { panic!("no own turn") };
    let watching = Watching::PullRequests { numbers: vec![7], until: FollowUntil::RequiredChecks };
    let hubs = EndedWait { id: wait.id, watching, ended: Some(ended_at) };
    assert_eq!(ended.into_iter().map(|task| task.wait).collect::<Vec<_>>(), [Some(hubs), None, None]);
}

fn goal() -> Goal {
    Goal {
        reply: None,
        blocked_at: None,
        created_at: None,
        objective: "Fix the build".into(),
        status: GoalStatus::Active,
        budget_tokens: None,
        used_tokens: 0,
        used_seconds: None,
        turns: None,
    }
}

#[test]
fn only_what_the_current_run_claims_to_report_is_passed_on() {
    let goal = goal();
    let todos = AgentReport::Todos(TodoList { items: Vec::new(), note: None });
    let said_by = |run| {
        let (run, report) = (RunId::new(run), Box::new(todos.clone()));
        let goal = WorkerEvent::GoalChanged { run, goal: Some(Box::new(goal.clone())) };
        [WorkerEvent::Reported { run, report }, goal]
    };
    let claiming = |claims: Capabilities| {
        let run = AgentRun { capabilities: Some(claims), ..run() };
        Execution { run: Some(run), ..running() }
    };
    let mut claims = Capabilities::default();
    let mut chat = Recorded::new();
    chat.runs(claiming(claims.clone()));
    for event in said_by(1) {
        chat.records(event);
    }
    claims.output.todos = Some(Claimed {});
    claims.turns.goals = Some(Claimed {});
    chat.runs(claiming(claims));
    for event in said_by(2) {
        chat.records(event);
    }
    assert_eq!(chat.chat.take_committed().unwrap().reports, []);

    for event in said_by(1) {
        chat.records(event);
    }
    let expected = [todos, AgentReport::Goal { goal: Some(goal) }].map(|report| (RunId::new(1), report));
    assert_eq!(chat.chat.take_committed().unwrap().reports, expected);
}

#[test]
fn a_goals_card_stays_at_its_block_until_the_person_decides() {
    use protocol::capability::turns::{GoalAction, GoalResolution};

    let mut chat = Recorded::new();
    let mut claims = Capabilities::default();
    claims.turns.goals = Some(Claimed {});
    let agent = AgentRun { capabilities: Some(claims), ..run() };
    chat.runs(Execution { run: Some(agent), ..running() });
    let mut goal = Goal { status: GoalStatus::Blocked, ..goal() };
    chat.says(1, EventBody::GoalBlocked { goal: Box::new(goal.clone()), resolution: None });
    let events = chat.chat.take_committed().unwrap().events;
    let blocked = &events.last().unwrap().event;
    let shown = |chat: &mut Recorded, goal: &Goal| {
        chat.records(WorkerEvent::GoalChanged { run: RunId::new(1), goal: Some(Box::new(goal.clone())) });
        let reports = chat.chat.take_committed().unwrap().reports;
        let [(_, AgentReport::Goal { goal: Some(goal) })] = reports.as_slice() else { panic!("missing goal") };
        goal.blocked_at
    };
    assert_eq!(shown(&mut chat, &goal), None, "before the agent names its reply");
    goal.reply = Some("m1".into());
    assert_eq!(shown(&mut chat, &goal), Some(blocked.place));
    goal.used_tokens += 10;
    assert_eq!(shown(&mut chat, &goal), Some(blocked.place), "as its usage changes");

    let resolution = GoalResolution { action: GoalAction::Resumed, wait_ms: None };
    chat.store.append(&id(), None, &EventBody::GoalResolved { blocked: blocked.seq, resolution }).unwrap();
    assert_eq!(shown(&mut chat, &goal), None);
}

/// The person has to see why a prompt they sent didn't go, and only one the agent can't have had is dropped.
#[test]
fn a_prompt_that_fails_says_why_in_the_log() {
    let why = || "no such program".to_owned();
    let dropped = EventBody::PromptDropped { prompt: Seq::FIRST };
    let (reason, stderr_tail) = (ExitReason::StartFailed, vec![why()]);
    let didnt_start = EventBody::AgentExited { reason, code: None, signal: None, stderr_tail };
    let refused = EventBody::Notice { level: NoticeLevel::Error, message: why(), subagent: None };
    let unconfirmed = EventBody::PromptUnconfirmed { prompt: Seq::FIRST, withdrawn: false };
    for (failure, logged) in [
        (PromptFailure::Launch(why()), vec![dropped.clone(), didnt_start]),
        (PromptFailure::Rejected(why()), vec![dropped, refused]),
        (PromptFailure::Unconfirmed(why()), vec![unconfirmed]),
    ] {
        let mut chat = Recorded::new();
        chat.store.submit_prompt(&mut chat.chat, &submission("a", Timing::Now)).unwrap();
        chat.runs(Execution::without_an_agent());
        chat.records(WorkerEvent::PromptFailed { prompt: "a".into(), failure });
        assert_eq!(chat.log()[1..], logged);
    }
}

#[test]
fn an_event_the_worker_sends_again_is_kept_once_as_it_first_came() {
    let mut chat = Recorded::mid_turn();
    let timing = Some(EventTiming { occurred_at_ms: 91, clock: EventClock::Worker, replayed: false });
    let raw = Some("raw line".to_owned());
    let says = |body, timing| {
        let said = Said { timing, raw: raw.clone(), ..said(body) };
        event(2, WorkerEvent::Said { run: RunId::new(1), said: Box::new(said) })
    };
    let first = says(text("m", "Found it."), timing);
    let again = says(text("m", "Found it."), None);
    let connected = FromWorker::default();
    assert_eq!(chat.store.record_worker_event(&mut chat.chat, &first, connected).unwrap(), Report::Recorded);
    assert_eq!(chat.store.record_worker_event(&mut chat.chat, &again, connected).unwrap(), Report::Repeated);

    let kept = chat.store.read_events(&id(), Seq::FIRST, 100, u64::MAX, true).unwrap().pop().unwrap();
    assert_eq!((kept.body, kept.raw, kept.timing), (text("m", "Found it."), raw, timing));
    let said = |body: &EventBody| matches!(body, EventBody::Assistant { .. });
    assert_eq!(chat.log().iter().filter(|body| said(body)).count(), 1);
}

#[test]
fn direct_loss_and_a_new_stream_retire_the_same_turn_and_its_archive_request() {
    for replacement in [false, true] {
        let mut chat = Recorded::mid_turn();
        let store = &chat.store;
        store.workspace_ready(&"w".into(), "/w", &"alder".into(), "main").unwrap();
        let turn = store.saved_schedule(&id()).unwrap().turn().unwrap();
        store.archive_request(&id(), turn, false).unwrap();
        if replacement {
            let mut fresh = event(1, WorkerEvent::ExecutionChanged(Box::new(Execution::without_an_agent())));
            fresh.source = SourceId { source: [2; 16], generation: [1; 16] };
            assert_eq!(
                store.record_worker_event(&mut chat.chat, &fresh, FromWorker::default()).unwrap(),
                Report::Recorded
            );
            assert_eq!(
                store.record_worker_event(&mut chat.chat, &fresh, FromWorker::default()).unwrap(),
                Report::Repeated
            );
        } else {
            store.worker_lost(&mut chat.chat).unwrap();
        }
        let saved = store.saved_schedule(&id()).unwrap();
        assert_eq!(saved.turn(), None);
        assert_eq!(saved.cursor.is_some(), replacement);
        assert_eq!(saved.execution.is_some(), replacement);
        let mut writer = super::super::super::lock(&store.writer);
        let tx = writer.transaction().unwrap();
        let take = super::super::super::archive_after_turn::take_archive_request;
        assert_eq!(take(&tx, &id(), turn).unwrap(), None);
    }
}

#[test]
fn a_turn_refreshes_the_workspace_once_even_when_its_result_is_replayed() {
    for (execution, outcome) in
        [(running(), TurnOutcome::Success), (running(), TurnOutcome::Error), (idle(), TurnOutcome::Success)]
    {
        let mut chat = Recorded::new();
        chat.runs(execution);
        assert!(!chat.chat.take_committed().unwrap().turn_ended);
        chat.records(turn_ended(outcome));
        assert!(chat.chat.take_committed().unwrap().turn_ended);
        for position in [2, 3] {
            let replay = event(position, turn_ended(outcome));
            let reported = chat.store.record_worker_event(&mut chat.chat, &replay, FromWorker::default()).unwrap();
            assert_eq!(reported, Report::Repeated);
            let committed = chat.chat.take_committed().unwrap();
            assert!(!committed.turn_ended && committed.facts.is_empty());
        }
    }
}

#[test]
fn replacement_and_worker_loss_retire_turns_but_a_stop_request_doesnt() {
    let mut chat = Recorded::mid_turn();
    chat.runs(Execution { foreground: Foreground::Running { turn: 2 }, ..running() });
    let committed = chat.chat.take_committed().unwrap();
    assert!(committed.turn_started && committed.turn_ended);
    let late = event(3, turn_ended(TurnOutcome::Error));
    let reported = chat.store.record_worker_event(&mut chat.chat, &late, FromWorker::default()).unwrap();
    assert_eq!(reported, Report::Repeated);
    chat.store.stop_chat(&mut chat.chat, protocol::model::StoppedBy::Person, true).unwrap();
    assert!(!chat.chat.take_committed().unwrap().turn_ended);
    chat.store.worker_lost(&mut chat.chat).unwrap();
    assert!(chat.chat.take_committed().unwrap().turn_ended);
    chat.store.worker_lost(&mut chat.chat).unwrap();
    assert!(!chat.chat.take_committed().unwrap().turn_ended);
}
