use std::sync::Arc;

use protocol::capability::conversation::Start;
use protocol::client::{ApiError, ErrorCode};
use protocol::event::{AgentTask, EventBody, ExitReason, TaskKind};
use protocol::fixtures::conversation_opened;
use protocol::model::{AgentSessionId, RunId, Seq, Session, SessionId, SessionStatus, Workspace};
use protocol::prompt::Prompt;
use protocol::worker::WorkerRequest;
use tokio::task::JoinHandle;

use crate::hub::Hub;
use crate::hub::carrying_on::Cause;
use crate::hub::stand_in_workers::{Asked, TIMEOUT, a_chat, a_turn, hub_with_stand_in_workers, the_agent_says};
use crate::hub::tests::flushed;
use crate::session::Item;

fn exited() -> EventBody {
    EventBody::AgentExited { reason: ExitReason::Requested, code: None, signal: Some(15), stderr_tail: vec![] }
}

/// What the agent is doing as its chat is restarted.
#[derive(Clone, Copy, Debug)]
enum Doing {
    Nothing,
    OnlyWaiting,
    Working,
    InTheBackground,
}

impl Doing {
    /// Whether restarting cuts it short, so the agent's exit has to be recorded before the next run starts.
    fn cut_short(self) -> bool {
        matches!(self, Doing::Working | Doing::InTheBackground)
    }
}

struct Chat {
    hub: Arc<Hub>,
    asked: Arc<Asked>,
    workspace: Workspace,
    id: SessionId,
    _dir: tempfile::TempDir,
}

impl Chat {
    /// A chat whose agent hasn't been started.
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = hub_with_stand_in_workers(dir.path());
        let (workspace, chat) = a_chat(&hub).await;
        Self { hub, asked, workspace, id: chat.id, _dir: dir }
    }

    /// A chat whose agent has opened its conversation in a turn, and is then `doing` it.
    async fn doing(doing: Doing) -> Self {
        let chat = Self::new().await;
        a_turn(&chat.hub, &chat.asked, &chat.id, Prompt::new("look around"), None).await;
        match doing {
            Doing::Nothing => {}
            Doing::OnlyWaiting => chat.lists(TaskKind::Wait).await,
            Doing::InTheBackground => chat.lists(TaskKind::Command).await,
            Doing::Working => {
                let (seq, _) = chat.hub.session_prompt(chat.id.clone(), None, Prompt::new("work"), None).await.unwrap();
                waiting::task::until(TIMEOUT, "the prompt to reach the agent", || {
                    chat.asked.prompts_given(&chat.id).contains(&seq)
                })
                .await;
                chat.says([EventBody::PromptTaken { prompt: seq }]).await;
            }
        }
        chat
    }

    async fn lists(&self, kind: TaskKind) {
        self.says([EventBody::AgentTasks { tasks: vec![AgentTask::new("t", kind)], stopped: Vec::new() }]).await;
    }

    async fn says(&self, said: impl IntoIterator<Item = EventBody>) {
        the_agent_says(&self.hub, &self.asked, &self.id, said).await;
    }

    fn record(&self) -> Session {
        self.hub.store.get_session(&self.id).unwrap().session
    }

    /// As a client reads it from the chat's record.
    fn run(&self) -> RunId {
        self.record().agent_capabilities.expect("an agent that's running").run
    }

    fn restart(&self, run: RunId, force: bool) -> JoinHandle<Result<Session, ApiError>> {
        let (hub, id) = (self.hub.clone(), self.id.clone());
        tokio::spawn(async move { hub.session_restart_agent(id, run, force).await })
    }

    /// Restarts the run `run`, which exits once it's stopped: before the restart finishes if restarting cuts what it's
    /// `doing` short, and otherwise after.
    async fn restarted(&self, run: RunId, doing: Doing) -> Session {
        let restarting = self.restart(run, true);
        if doing.cut_short() {
            waiting::task::until(TIMEOUT, "the agent to be stopped", || self.stops() == 1).await;
            self.says([exited()]).await;
        }
        let restarted =
            tokio::time::timeout(TIMEOUT, restarting).await.expect("the restart finished").unwrap().unwrap();
        if !doing.cut_short() {
            let body = Box::new(exited());
            self.hub
                .route(&self.id, Item::Event { run, body, raw: None, attachments: Vec::new(), seq: None, timing: None })
                .await;
            flushed(&self.hub.live_session(&self.id).await.unwrap()).await;
        }
        restarted
    }

    /// The conversation the agent's first run opened.
    fn opened(&self) -> AgentSessionId {
        let log = self.hub.store.read_events(&self.id, Seq::FIRST, 1000, u64::MAX, false).unwrap();
        let opened = log.into_iter().find_map(|event| {
            let EventBody::AgentInit { agent_session_id, .. } = event.body else { return None };
            agent_session_id
        });
        opened.expect("its first run opened a conversation")
    }

    fn stops(&self) -> usize {
        let stop = |request: &WorkerRequest| {
            let WorkerRequest::AgentStop(stop) = request else { return None };
            (stop.session_id == self.id).then_some(())
        };
        self.asked.requests(stop).len()
    }

    fn starts(&self) -> Vec<(RunId, Start)> {
        self.asked.launches(&self.id).into_iter().map(|spec| (spec.run, spec.start)).collect()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restart_stops_the_run_and_starts_another_on_the_same_conversation_and_the_chat_goes_on() {
    let cases = [
        (Doing::Nothing, SessionStatus::Idle, false),
        (Doing::OnlyWaiting, SessionStatus::Background, false),
        (Doing::Working, SessionStatus::Interrupted, true),
        (Doing::InTheBackground, SessionStatus::Interrupted, true),
    ];
    for (doing, status, held) in cases {
        let chat = Chat::doing(doing).await;
        let run = chat.run();

        let restarted = chat.restarted(run, doing).await;
        let after_its_exit = chat.record();
        chat.says([conversation_opened(chat.opened())]).await;
        let reopened = chat.record();
        let again = tokio::time::timeout(TIMEOUT, chat.restart(run, true)).await.unwrap().unwrap();
        let went_on = a_turn(&chat.hub, &chat.asked, &chat.id, Prompt::new("carry on"), None).await;

        let starts = chat.starts();
        let [(first, _), (second, resumed)] = &starts[..] else { panic!("{doing:?}: started {starts:?}") };
        assert_eq!((*first, chat.stops()), (run, 1), "{doing:?}: the run was stopped once");
        assert_eq!(resumed, &Start::Resume { conversation: chat.opened() }, "{doing:?}");
        let state = |session: &Session| {
            let run = session.agent_capabilities.as_ref().map(|claims| claims.run);
            (run, session.status, session.queue_held, session.background_tasks.clone())
        };
        let (run, status_now, held_now, _) = state(&restarted);
        assert_eq!((run, status_now, held_now), (Some(*second), status, held), "{doing:?}: as a stop leaves it");
        assert_eq!(state(&after_its_exit), state(&restarted), "{doing:?}: the stopped run's exit changed nothing");
        assert_eq!(state(&reopened), state(&restarted), "{doing:?}: opening the conversation started no turn");
        assert_eq!(state(&again.unwrap()), state(&restarted), "{doing:?}: sent again, it did nothing");
        assert_eq!(went_on.run, *second, "{doing:?}: the next prompt went to the new run");
    }
}

#[tokio::test]
async fn reopening_after_a_failed_request_leaves_the_chat_idle_with_the_same_failure() {
    use protocol::event::TurnOutcome;
    use protocol::fixtures::{request_failed, turn_ended};

    let chat = Chat::doing(Doing::Working).await;
    let mut failed = turn_ended(TurnOutcome::Error);
    let EventBody::TurnEnded { request_failed: on_request, .. } = &mut failed else { unreachable!() };
    *on_request = true;
    chat.says([request_failed("Limit reached", None), failed]).await;
    let before = chat.record();
    assert!(before.turn_failed());

    let prompts = chat.asked.prompts_given(&chat.id);
    chat.restarted(chat.run(), Doing::Nothing).await;
    chat.says([conversation_opened(chat.opened())]).await;

    let after = chat.record();
    assert_eq!(after.status, SessionStatus::Idle);
    assert!(after.turn_failed());
    assert_eq!(after.reply_seq, before.reply_seq);
    assert!(after.queue_held);
    assert_eq!(chat.asked.prompts_given(&chat.id), prompts, "restarting sent nothing");

    let next = a_turn(&chat.hub, &chat.asked, &chat.id, Prompt::new("Continue"), None).await;
    assert_eq!(Some(next.run), after.agent_capabilities.map(|agent| agent.run));
    assert!(!chat.record().turn_failed());
}

#[tokio::test]
async fn a_restart_does_nothing_without_its_run_and_is_refused_while_the_machine_cant_be_reached() {
    let never_started = Chat::new().await;
    let chat = Chat::doing(Doing::Nothing).await;
    let run = chat.run();
    let (hub, workspace) = (&chat.hub, &chat.workspace);
    hub.disconnected.mark(&workspace.id, &workspace.instance_id, Cause::ConnectionDropped, true, None);

    let nothing = tokio::time::timeout(TIMEOUT, never_started.restart(run, false)).await.unwrap().unwrap();
    let refused = tokio::time::timeout(TIMEOUT, chat.restart(run, true)).await.unwrap().unwrap().unwrap_err();
    let another_run = tokio::time::timeout(TIMEOUT, chat.restart(RunId::new(99), true)).await.unwrap().unwrap();

    assert_eq!(nothing.unwrap().status, SessionStatus::Idle);
    assert_eq!((never_started.stops(), never_started.starts().len()), (0, 0), "no agent was started or stopped");
    assert_eq!(refused.code, ErrorCode::Conflict, "{refused}");
    assert!(another_run.is_ok(), "a run that isn't the chat's is left alone, reached or not: {another_run:?}");
    assert_eq!((chat.stops(), chat.starts().len(), chat.run()), (0, 1, run));
}

#[tokio::test]
async fn restarting_an_agent_at_work_without_force_is_refused_and_stops_nothing() {
    let chat = Chat::doing(Doing::Working).await;
    let run = chat.run();

    let refused = tokio::time::timeout(TIMEOUT, chat.restart(run, false)).await.unwrap().unwrap().unwrap_err();

    assert_eq!(refused.code, ErrorCode::NeedsForce, "{refused}");
    assert_eq!((chat.stops(), chat.starts().len()), (0, 1));
    assert_eq!((chat.record().status, chat.run()), (SessionStatus::Running, run));
}

#[tokio::test]
async fn recovering_history_only_for_the_current_run_and_retrying_until_it_takes_a_prompt() {
    use protocol::capability::conversation::HistoryItem;
    use protocol::worker::{Ask as _, AskReply, RecentHistory, RecoverHistory};

    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = super::switching::agents(dir.path());
    let (workspace, chat) = a_chat(&hub).await;
    let chat = Chat { hub, asked, workspace, id: chat.id, _dir: dir };
    a_turn(&chat.hub, &chat.asked, &chat.id, Prompt::new("look around"), None).await;
    let (hub, id, workspace) = (&chat.hub, &chat.id, &chat.workspace.id);
    let link = hub.ensure_worker(workspace).await.unwrap();
    let previous = chat.run();
    chat.says([exited()]).await;
    let (prompt, _) = hub.session_prompt(id.clone(), None, Prompt::new("still waiting"), None).await.unwrap();
    let live = hub.live_session(id).await.unwrap();
    live.delivered().await;
    let run = chat.run();
    assert_ne!(previous, run);
    assert_eq!(chat.starts().last().unwrap().1, Start::Resume { conversation: chat.opened() });
    let recover = |run| hub.answer_ask(workspace, &link, id.clone(), RecoverHistory { run }.into_ask());
    assert_eq!(recover(previous).await.unwrap_err().code, ErrorCode::Conflict);
    let items = vec![HistoryItem::User { text: "look around".into() }];
    assert_eq!(recover(run).await.unwrap(), AskReply::RecentHistory(RecentHistory { items: items.clone() }));

    let mut opened = conversation_opened("replacement".into());
    let EventBody::AgentInit { recovered, .. } = &mut opened else { unreachable!() };
    *recovered = true;
    chat.says([opened.clone(), EventBody::PromptDropped { prompt }, exited()]).await;
    let retry = a_turn(hub, &chat.asked, id, Prompt::new("try again"), None).await;
    let Start::Handoff { history, conversation: Some(next) } = retry.start else {
        panic!("missing recovery: {:?}", retry.start)
    };
    assert_eq!(history, items);
    assert_ne!(next.as_str(), "replacement");

    let late = Item::Event { run, body: Box::new(opened), raw: None, attachments: Vec::new(), seq: None, timing: None };
    hub.route(id, late).await;
    flushed(&live).await;
    live.restart_agent(retry.run, false).await.unwrap();
    assert_eq!(chat.starts().last().unwrap().1, Start::Resume { conversation: next });
}

#[tokio::test]
async fn diagnostics_distinguish_a_restart_from_a_successful_reply() {
    use diagnostics::{Entry, Fact, History};
    use protocol::event::diagnostic::Report;
    let chat = Chat::doing(Doing::Working).await;
    let first = chat.run();
    let mut refused = protocol::fixtures::request_failed("bad request", None);
    let EventBody::RequestFailed { failure, .. } = &mut refused else { panic!() };
    failure.http_status = Some(400);
    chat.says([refused.clone(), refused]).await;
    chat.restarted(first, Doing::Working).await;
    let second = chat.run();
    let mut history = History::default();
    let events = chat.hub.store.read_events(&chat.id, Seq::FIRST, 100, u64::MAX, false).unwrap();
    let entries = events.iter().filter_map(Entry::recorded).filter_map(|e| history.record(e)).collect::<Vec<_>>();
    let restart = entries.iter().find(|e| matches!(e.fact, Fact::Report(Report::RestartRequested { .. }))).unwrap();
    assert_eq!(restart.run, Some(first));
    let start = entries.iter().find(|e| matches!(e.fact, Fact::AgentStarted { .. }) && e.run == Some(second)).unwrap();
    assert!(restart.seq < start.seq);
    let failure = history.failure().unwrap();
    assert!(failure.previous_failure_seq.is_some());
    assert_eq!(failure.next_success_seq, None);
    a_turn(&chat.hub, &chat.asked, &chat.id, Prompt::new("try again"), None).await;
    let after = chat.hub.store.diagnostics(&chat.id, chat.record().last_seq, None).unwrap();
    let recovered = after.failure().unwrap();
    assert_eq!(recovered.entry.seq, failure.entry.seq);
    assert!(recovered.next_success_seq.is_some_and(|seq| seq > start.seq));
}
