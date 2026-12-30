use std::path::PathBuf;
use std::sync::Arc;

use protocol::client::ErrorCode;
use protocol::terminal::{TerminalSize, Typed};
use protocol::worker::archiving::{ArchiveProgress, ArchiveReached, ArchiveStep};
use protocol::worker::terminals::{TerminalStart, TerminalTyped};
use protocol::worker::{ArchiveScript, RepoSource};
use rrpc::Error;
use test_worker::ExecutionsLink;
use tokio::sync::{mpsc, watch};
use worker_execution::testing::{Launches, stand_in};
use worker_execution::{OpenExecutions, PreparedChat};

use super::super::super::State;
use super::super::super::tests::config;
use super::super::worker_ending::{Agent, delivery};
use super::emptying::Emptying;
use crate::{Config, testing};

const PTY_STARTER: &str = env!("CARGO_BIN_FILE_SESSION_STARTER_session_starter");
const ATTEMPT: u64 = 7;

/// A worker in `room`, whose workspace has a file in it.
struct Worker {
    state: Arc<State>,
    executions: Arc<OpenExecutions>,
    workspace: PathBuf,
}

impl Worker {
    fn new(room: &tempfile::TempDir) -> Self {
        let workspace = room.path().join("workspace");
        if !workspace.exists() {
            process::testing::repository_with_a_commit(&workspace);
        }
        let config = Config { pty_starter: PTY_STARTER.into(), ..config(room.path()) };
        std::fs::create_dir_all(config.state_dir.join(protocol::paths::AGENTS_DIR)).unwrap();
        let state = Arc::new(State::new(config, watch::channel(None).1));
        Self { state, executions: Arc::default(), workspace }
    }

    fn emptying(&self, attempt: u64) -> Emptying {
        Emptying { state: self.state.clone(), executions: self.executions.clone(), attempt }
    }

    fn ask(&self, step: ArchiveStep) {
        self.emptying(ATTEMPT).ask(step).unwrap();
    }

    fn progress(&self) -> Option<ArchiveReached> {
        let progress = self.state.archive.progress.borrow().1.clone()?;
        assert_eq!(progress.attempt, ATTEMPT);
        Some(progress.reached)
    }

    async fn reached(&self, wanted: impl Fn(&ArchiveReached) -> bool) -> ArchiveReached {
        waiting::task::wait_ok(|| {
            let progress = self.progress();
            progress.clone().filter(&wanted).ok_or(format!("the next step to be reached: {progress:?}"))
        })
        .await
    }

    /// Its chat `s`, prompted once.
    async fn prompted(&self, chat: Arc<dyn PreparedChat>) -> ExecutionsLink {
        self.executions.prepare("s".into(), chat).unwrap();
        let link = ExecutionsLink::to(self.executions.connect().chat(&"s".into(), false).unwrap());
        link.client().deliver("s".into(), delivery("a")).await.unwrap();
        link
    }

    /// Adds a line to `ran` in the workspace.
    fn script(&self, then: &str) -> ArchiveStep {
        let path = self.workspace.to_str().unwrap().to_owned();
        let source = RepoSource::Checkout { path: path.clone() };
        let script = Some(format!("echo ran >> ran; {then}"));
        ArchiveStep::Script(Box::new(ArchiveScript { script, source, path, env: Vec::new() }))
    }

    fn times_run(&self) -> usize {
        std::fs::read_to_string(self.workspace.join("ran")).unwrap_or_default().lines().count()
    }
}

fn over(reached: &ArchiveReached) -> bool {
    matches!(reached, ArchiveReached::ScriptEnded { .. } | ArchiveReached::ScriptUnknown)
}

#[tokio::test]
async fn closing_refuses_prompts_and_leaves_the_agent_and_draining_waits_for_it_to_go() {
    let room = tempfile::tempdir().unwrap();
    let (worker, agent) = (Worker::new(&room), Agent::default());
    let link = worker.prompted(agent.clone().prepared()).await;
    assert_eq!(worker.progress(), None);

    worker.ask(ArchiveStep::Close);
    assert_eq!(worker.progress(), Some(ArchiveReached::Closed));
    assert_eq!(link.client().deliver("s".into(), delivery("b")).await, Err(Error::Unavailable));
    let told = agent.told.notified();
    tokio::pin!(told);
    assert!(super::super::worker_ending::is_pending(told.as_mut()).await, "it ended the agent");

    worker.ask(ArchiveStep::Drain);
    waiting::task::for_signal("the agent to be told to exit", told).await;
    assert_eq!(worker.progress(), Some(ArchiveReached::Closed));
    agent.exits.notify_one();
    worker.reached(|reached| *reached == ArchiveReached::Drained).await;
}

#[tokio::test]
async fn one_attempts_script_runs_once_however_often_and_of_whichever_worker_its_asked() {
    let room = tempfile::tempdir().unwrap();
    let worker = Worker::new(&room);
    let ended = ArchiveReached::ScriptEnded { code: Some(3), error: None };

    // Asking for the script asks for the drain before it.
    worker.ask(worker.script("exit 3"));
    worker.ask(worker.script("exit 3"));
    assert_eq!(worker.reached(over).await, ended);
    worker.ask(worker.script("exit 3"));
    assert_eq!(worker.emptying(ATTEMPT + 1).ask(ArchiveStep::Close), Err(Error::Conflict));
    let replacement = Worker::new(&room);
    replacement.ask(replacement.script("exit 3"));

    assert_eq!(replacement.reached(over).await, ended);
    assert_eq!(worker.progress(), Some(ended));
    assert_eq!(worker.times_run(), 1);
}

/// It may have moved or deleted things, and a record cut short says as much.
#[tokio::test]
async fn a_script_that_nobody_saw_end_isnt_run_again_unless_its_for_another_attempt() {
    for cut_short in [false, true] {
        let room = tempfile::tempdir().unwrap();
        let earlier = Worker::new(&room).emptying(ATTEMPT);
        earlier.record(ArchiveReached::ScriptRunning).unwrap();
        if cut_short {
            std::fs::write(earlier.record_path(), "").unwrap();
        }

        let worker = Worker::new(&room);
        worker.ask(worker.script("exit"));
        assert_eq!(worker.reached(over).await, ArchiveReached::ScriptUnknown);
        assert_eq!(worker.times_run(), 0);
    }

    let room = tempfile::tempdir().unwrap();
    Worker::new(&room).emptying(ATTEMPT - 1).record(ArchiveReached::ScriptRunning).unwrap();
    let worker = Worker::new(&room);
    worker.ask(worker.script("exit"));
    assert_eq!(worker.reached(over).await, ArchiveReached::ScriptEnded { code: Some(0), error: None });
    assert_eq!(worker.times_run(), 1);
}

#[tokio::test(start_paused = true)]
async fn an_agent_nobody_saw_exit_keeps_the_script_from_running_each_time_its_asked() {
    let room = tempfile::tempdir().unwrap();
    let worker = Worker::new(&room);
    let lost = |request: protocol::worker::executions::LaunchRequest| {
        // Its output is dropped at once, so nothing can say that it exited.
        stand_in(request.opening.run, |_| Arc::new(agents::testing::Stubborn::new(mpsc::channel(1).0, Arc::default())))
    };
    let _link = worker.prompted(Arc::new(Launches(lost))).await;

    for _ in 0..2 {
        worker.ask(worker.script("exit"));
        assert_eq!(worker.progress(), Some(ArchiveReached::Closed), "the last failure can't pass for the answer");
        let mut progress = worker.state.archive.progress.subscribe();
        let failed = progress.wait_for(|(_, progress)| {
            matches!(progress, Some(ArchiveProgress { reached: ArchiveReached::DrainFailed(_), .. }))
        });
        // The clock is paused, so however long the agent is given to exit, this takes no time.
        failed.await.unwrap();
    }

    assert_eq!(worker.times_run(), 0);
}

/// Windows deletes no folder that a shell is in.
#[tokio::test]
async fn draining_ends_a_terminal_so_its_folder_can_be_deleted() {
    let room = tempfile::tempdir().unwrap();
    let worker = Worker::new(&room);
    let start = TerminalStart {
        terminal: "shell".into(),
        size: TerminalSize { cols: 80, rows: 24 },
        cwd: worker.workspace.to_str().unwrap().to_owned(),
        env: [("SHELL", "/bin/sh"), ("HOME", room.path().to_str().unwrap())]
            .map(|(name, value)| (name.into(), value.into()))
            .into(),
        opened_at_ms: 0,
    };
    let (terminals, given) = (&worker.state.terminals, Arc::new(testing::given()));
    let typed = || terminals.typed(TerminalTyped { terminal: "shell".into(), typed: Typed::Text { text: "x".into() } });
    terminals.start(start.clone(), given.clone()).await.unwrap();
    assert_eq!(typed(), Ok(()));

    worker.ask(ArchiveStep::Drain);
    worker.reached(|reached| *reached == ArchiveReached::Drained).await;

    assert_eq!(typed().unwrap_err().code, ErrorCode::NotFound, "the shell was still running");
    assert_eq!(terminals.start(start, given).await.unwrap_err().message, "the worker is stopping");
    std::fs::remove_dir_all(&worker.workspace).unwrap();
}
