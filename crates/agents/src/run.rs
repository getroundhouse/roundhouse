use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use process::ProcessRecord;
use protocol::event::EventBody;
use tokio::sync::{mpsc, watch};
use tracing::{Span, warn};

use crate::{AgentOutput, CliProcess};

/// Time for a CLI asked to exit to stop its own tools, before its group is killed.
const STOP_GRACE: Duration = Duration::from_secs(3);

pub(crate) struct Run {
    /// Change the launch number and record together when Antigravity or Claude replaces the CLI.
    cli: Mutex<CliProcess>,
    /// Set before what the CLI said has all been read.
    gone: AtomicBool,
    requested: watch::Sender<bool>,
    exited: watch::Sender<bool>,
    pid_file: Option<PathBuf>,
    output: tokio::sync::Mutex<Option<mpsc::Sender<AgentOutput>>>,
    /// The span it was launched in, for a task begun for it outside any of its spans.
    span: Span,
}

impl Run {
    pub(crate) fn new(record: ProcessRecord, pid_file: Option<PathBuf>, output: mpsc::Sender<AgentOutput>) -> Run {
        Run {
            cli: Mutex::new(CliProcess { record, number: 1 }),
            gone: AtomicBool::new(false),
            requested: watch::channel(false).0,
            exited: watch::channel(false).0,
            pid_file,
            output: tokio::sync::Mutex::new(Some(output)),
            span: Span::current(),
        }
    }

    pub(crate) fn span(&self) -> Span {
        self.span.clone()
    }

    pub(crate) fn pid(&self) -> u32 {
        self.cli.lock().record.pid
    }

    pub(crate) fn cli(&self) -> Option<CliProcess> {
        let cli = self.cli.lock();
        (cli.record.pid != 0).then(|| cli.clone())
    }

    /// Called once the previous CLI has exited.
    pub(crate) fn replaced(&self, record: ProcessRecord) {
        let mut cli = self.cli.lock();
        cli.number += 1;
        cli.record = record;
    }

    /// Forgets the pid, so nothing signals the reaped CLI's pid from now on.
    pub(crate) fn reaped(&self) {
        self.cli.lock().record.pid = 0;
    }

    pub(crate) fn is_gone(&self) -> bool {
        self.gone.load(Ordering::SeqCst)
    }

    pub(crate) fn mark_gone(&self) {
        self.gone.store(true, Ordering::SeqCst);
    }

    pub(crate) fn requested(&self) -> bool {
        *self.requested.borrow()
    }

    pub(crate) async fn stop_asked(&self) {
        let _ = self.requested.subscribe().wait_for(|requested| *requested).await;
    }

    pub(crate) async fn emit(&self, output: AgentOutput) {
        let mut sender = self.output.lock().await;
        let closes = matches!(output, AgentOutput::Exited { .. });
        if let Some(sender) = sender.as_ref() {
            let _ = sender.send(output).await;
        }
        if closes {
            *sender = None;
        }
    }

    pub(crate) async fn event(&self, body: EventBody, raw: Option<String>) {
        self.emit(AgentOutput::event(body, raw)).await;
    }

    pub(crate) async fn stop(&self) {
        self.requested.send_replace(true);
        stop_group(|| self.pid(), self.exited.subscribe()).await;
    }

    /// Terminates the CLI's process group without marking the stop as asked for, for a CLI the adapter can't go on
    /// with, so its exit says it wasn't asked for.
    pub(crate) fn terminate(&self) {
        process::signal_group(self.pid(), process::Signal::Terminate);
    }

    /// What dropping the run's handle does, so cancelling a start or a one-off call kills the group even before the
    /// CLI has answered.
    pub(crate) fn kill_unless_gone(&self) {
        if !self.is_gone() {
            self.requested.send_replace(true);
            process::signal_group(self.pid(), process::Signal::Kill);
        }
    }

    pub(crate) async fn exit(&self, code: Option<i32>, signal: Option<i32>, stderr_tail: Vec<String>, requested: bool) {
        if let Some(path) = &self.pid_file {
            let _ = tokio::fs::remove_file(path).await;
        }
        self.emit(AgentOutput::Exited { code, signal, stderr_tail, requested }).await;
        self.exited.send_replace(true);
    }
}

/// `pid` is read again before the kill, since the CLI may have been replaced or reaped meanwhile. Once `exited` has
/// said so, the CLI's pid may be another process's, so it's left alone.
pub(crate) async fn stop_group(pid: impl Fn() -> u32, mut exited: watch::Receiver<bool>) {
    if *exited.borrow() {
        return;
    }
    process::signal_group(pid(), process::Signal::Terminate);
    if tokio::time::timeout(STOP_GRACE, exited.wait_for(|done| *done)).await.is_err() {
        let pid = pid();
        // A pid of 0 is a CLI that has been reaped, whose output is still being read, so it ignored nothing.
        if pid != 0 {
            warn!(
                name: "agent.process_not_stopped",
                pid,
                grace = ?STOP_GRACE,
                "A CLI hadn't exited after SIGTERM, so its group is killed"
            );
            process::signal_group(pid, process::Signal::Kill);
        }
        let _ = exited.wait_for(|done| *done).await;
    }
}

#[cfg(test)]
mod tests {
    use protocol::event::AgentRunState;
    use tracing::error_span;

    use super::*;

    #[test]
    fn a_runs_span_is_the_one_it_was_launched_in_wherever_its_asked_for() {
        let logs = telemetry_sdk::testing::Logs::capture();
        let launched = error_span!("agent", session_id = "s");
        let run = launched.in_scope(|| Run::new(ProcessRecord::capture(std::process::id()), None, mpsc::channel(1).0));

        error_span!("another", session_id = "another").in_scope(|| {
            run.span().in_scope(|| warn!(name: "a.run", "A task of the run's"));
        });

        assert_eq!(logs.events()[0]["context"]["session_id"], "s");
    }

    #[tokio::test]
    async fn a_run_that_exits_says_so_once_forgets_its_record_and_signals_nothing_after() {
        let dir = tempfile::tempdir().unwrap();
        let record = dir.path().join("run.pid");
        std::fs::write(&record, "1").unwrap();
        let (output, mut said) = mpsc::channel(8);
        let run = Run::new(ProcessRecord::capture(std::process::id()), Some(record.clone()), output);

        run.reaped();
        assert!(run.cli().is_none());
        assert_eq!(run.pid(), 0);
        run.exit(Some(0), None, vec!["bye".into()], true).await;
        run.event(EventBody::AgentState { state: AgentRunState::Idle }, None).await;
        stop_group(|| panic!("a run that has exited was signalled"), run.exited.subscribe()).await;

        let exited = said.recv().await;
        assert!(
            matches!(&exited, Some(AgentOutput::Exited { code: Some(0), signal: None, stderr_tail, requested: true })
                if *stderr_tail == ["bye"]),
            "{exited:?}"
        );
        assert!(said.recv().await.is_none(), "the run said more after it exited");
        assert!(!record.exists());
    }

    /// On Windows every signal ends the CLI at once.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_cli_that_ignores_sigterm_is_killed_once_the_grace_is_up() {
        let dir = tempfile::tempdir().unwrap();
        let ready = dir.path().join("ready");
        let sh = std::path::Path::new("/bin/sh");
        let mut command = crate::starting::piped(sh, dir.path());
        command.args(["-c", "trap '' TERM; : > ready; exec sleep 100"]);
        let environment = process::testing::WholeEnvironment::for_a_test(dir.path()).given();
        let mut child = crate::starting::start(&mut command, sh, dir.path(), &environment).unwrap();
        let (output, mut said) = mpsc::channel(8);
        let run = std::sync::Arc::new(Run::new(ProcessRecord::capture(child.id().unwrap()), None, output));
        tokio::spawn({
            let run = run.clone();
            async move {
                let status = child.wait().await.unwrap();
                run.reaped();
                run.mark_gone();
                run.exit(status.code(), crate::stdio::signal_of(status), Vec::new(), run.requested()).await;
            }
        });
        waiting::task::until(Duration::from_secs(5), "the CLI ignores SIGTERM", || ready.exists()).await;
        // So the grace passes at once. Nothing else waits on the clock, which would jump past it too.
        tokio::time::pause();

        run.stop().await;

        let exited = said.recv().await;
        assert!(matches!(exited, Some(AgentOutput::Exited { signal: Some(9), requested: true, .. })), "{exited:?}");
    }
}
