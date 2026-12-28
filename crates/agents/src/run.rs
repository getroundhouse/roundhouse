use std::io;
use std::path::PathBuf;
use std::process::ExitStatus;
use std::time::Duration;

use parking_lot::Mutex;
use process::{GroupChild, ProcessRecord};
use protocol::event::EventBody;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tracing::{Span, warn};

use crate::stdio::signal_of;
use crate::{AgentOutput, CliProcess};

/// Time for a CLI asked to exit to stop its own tools, before its group is killed.
const STOP_GRACE: Duration = Duration::from_secs(3);

pub(crate) struct Run {
    /// Change the launch number and record together when Antigravity or Claude replaces the CLI.
    cli: Mutex<CliProcess>,
    /// Set before what the CLI said has all been read.
    gone: watch::Sender<bool>,
    requested: watch::Sender<bool>,
    /// Dropped without saying so once nothing can say whether the CLI has exited.
    exited: Mutex<Option<watch::Sender<bool>>>,
    seen_to_exit: watch::Receiver<bool>,
    pid_file: Option<PathBuf>,
    output: tokio::sync::Mutex<Option<mpsc::Sender<AgentOutput>>>,
    /// The span it was launched in, for a task begun for it outside any of its spans.
    span: Span,
}

impl Run {
    pub(crate) fn new(
        record: ProcessRecord,
        pid_file: Option<PathBuf>,
        output: mpsc::Sender<AgentOutput>,
        gone: watch::Sender<bool>,
    ) -> Run {
        let (exited, seen_to_exit) = watch::channel(false);
        Run {
            cli: Mutex::new(CliProcess { record, number: 1 }),
            gone,
            requested: watch::channel(false).0,
            exited: Mutex::new(Some(exited)),
            seen_to_exit,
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
        *self.gone.borrow()
    }

    pub(crate) fn mark_gone(&self) {
        self.gone.send_replace(true);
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

    /// `false` once nothing can say whether the CLI has exited.
    pub(crate) async fn stop(&self) -> bool {
        self.requested.send_replace(true);
        stop_group(|| self.pid(), self.seen_to_exit.clone()).await
    }

    /// Waits for the task that watches the CLI, which says whether it saw the CLI exit. One that didn't, or panicked,
    /// leaves nothing that could, so the output ends without an exit.
    pub(crate) async fn watched_by(&self, watching: JoinHandle<bool>) {
        if watching.await.unwrap_or(false) {
            return;
        }
        self.reaped();
        self.mark_gone();
        *self.output.lock().await = None;
        self.exited.lock().take();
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
        if let Some(exited) = &*self.exited.lock() {
            exited.send_replace(true);
        }
    }
}

/// The code and signal a CLI exited with.
pub(crate) type Ended = (Option<i32>, Option<i32>);

/// How `child` exited. A failed wait doesn't show that it did: a debugger can take a live child from this process on a
/// Mac. That's `None`, and nothing may signal its pid from then on, which could be another process's.
pub(crate) fn ended(waited: io::Result<ExitStatus>, child: GroupChild) -> Option<Ended> {
    match waited {
        Ok(status) => Some((status.code(), signal_of(status))),
        Err(error) => {
            warn!(name: "agent.exit_unseen", %error, "Couldn't wait for a CLI, so it may still be running");
            process::let_go(child);
            None
        }
    }
}

/// Whether the CLI was seen to exit. It wasn't if `exited` closes without saying so.
///
/// `pid` is read again before the kill, since the CLI may have been replaced or reaped meanwhile. Once `exited` has
/// said so or closed, the CLI's pid may be another process's, so it's left alone.
pub(crate) async fn stop_group(pid: impl Fn() -> u32, mut exited: watch::Receiver<bool>) -> bool {
    // A supervisor can report exit and drop the sender together. Read its final value even on a closed channel.
    let closed = exited.has_changed().is_err();
    let done = *exited.borrow();
    if closed || done {
        return done;
    }
    process::signal_group(pid(), process::Signal::Terminate);
    if let Ok(seen) = tokio::time::timeout(STOP_GRACE, seen(&mut exited)).await {
        seen
    } else {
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
        seen(&mut exited).await
    }
}

async fn seen(exited: &mut watch::Receiver<bool>) -> bool {
    exited.wait_for(|exited| *exited).await.is_ok()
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
        let run = launched.in_scope(|| {
            let record = ProcessRecord::capture(std::process::id());
            Run::new(record, None, mpsc::channel(1).0, watch::Sender::default())
        });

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
        let launched = ProcessRecord::capture(std::process::id());
        let run = Run::new(launched, Some(record.clone()), output, watch::Sender::default());

        run.reaped();
        assert!(run.cli().is_none());
        assert_eq!(run.pid(), 0);
        run.exit(Some(0), None, vec!["bye".into()], true).await;
        run.event(EventBody::AgentState { state: AgentRunState::Idle }, None).await;
        assert!(stop_group(|| panic!("a run that has exited was signalled"), run.seen_to_exit.clone()).await);

        let exited = said.recv().await;
        assert!(
            matches!(&exited, Some(AgentOutput::Exited { code: Some(0), signal: None, stderr_tail, requested: true })
                if *stderr_tail == ["bye"]),
            "{exited:?}"
        );
        assert!(said.recv().await.is_none(), "the run said more after it exited");
        assert!(!record.exists());
    }

    #[tokio::test(start_paused = true)]
    async fn a_stop_says_whether_the_exit_was_seen_whenever_that_comes() {
        type End = fn(watch::Sender<bool>);
        let ends: [(End, bool); 2] = [(|exited| _ = exited.send_replace(true), true), (drop, false)];
        for (end, seen) in ends {
            let (exited, seen_to_exit) = watch::channel(false);
            let watching = seen_to_exit.clone();
            end(exited);
            assert_eq!(stop_group(|| panic!("a pid that isn't the CLI's was signalled"), watching).await, seen);

            for waited in [Duration::ZERO, STOP_GRACE] {
                let (exited, seen_to_exit) = watch::channel(false);
                let stopping = tokio::spawn(stop_group(|| 0, seen_to_exit));
                tokio::task::yield_now().await;
                tokio::time::advance(waited).await;
                tokio::task::yield_now().await;
                assert!(!stopping.is_finished(), "it hasn't exited after {waited:?}");

                end(exited);
                assert_eq!(stopping.await.unwrap(), seen, "after {waited:?}");
            }
        }
    }

    #[tokio::test]
    async fn a_supervisor_that_panics_ends_the_output_without_an_exit() {
        let (output, mut said) = mpsc::channel(8);
        // No process can have this pid, so nothing here can signal one.
        let record = ProcessRecord { pid: u32::MAX, started: String::new() };
        let run = Run::new(record, None, output, watch::Sender::default());

        run.watched_by(tokio::spawn(async { panic!("the supervisor failed") })).await;

        assert_eq!((run.is_gone(), run.cli().is_none()), (true, true));
        assert!(said.recv().await.is_none());
        assert!(!run.stop().await);
    }

    /// The CLI answers once it's asked, so one that still can wasn't killed.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_cli_that_couldnt_be_waited_for_hasnt_exited_and_isnt_signalled() {
        let dir = tempfile::tempdir().unwrap();
        let sh = std::path::Path::new("/bin/sh");
        let mut command = crate::starting::piped(sh, dir.path());
        command.args(["-c", "until [ -e asked ]; do sleep 0.05; done; : > answered; exec sleep 100"]);
        let environment = process::testing::WholeEnvironment::for_a_test(dir.path()).given();
        let child = crate::starting::start(&mut command, sh, dir.path(), &environment).unwrap();
        let pid = child.id().unwrap();

        assert_eq!(ended(Err(io::Error::from_raw_os_error(10)), child), None);

        std::fs::write(dir.path().join("asked"), "").unwrap();
        let answered = dir.path().join("answered");
        waiting::task::wait("the CLI to answer", || answered.exists()).await;
        process::testing::reap(pid);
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
        let run = std::sync::Arc::new(Run::new(
            ProcessRecord::capture(child.id().unwrap()),
            None,
            output,
            watch::Sender::default(),
        ));
        tokio::spawn({
            let run = run.clone();
            async move {
                let status = child.wait().await.unwrap();
                run.reaped();
                run.mark_gone();
                run.exit(status.code(), signal_of(status), Vec::new(), run.requested()).await;
            }
        });
        waiting::task::wait("the CLI ignores SIGTERM", || ready.exists()).await;
        // So the grace passes at once. Nothing else waits on the clock, which would jump past it too.
        tokio::time::pause();

        run.stop().await;

        let exited = said.recv().await;
        assert!(matches!(exited, Some(AgentOutput::Exited { signal: Some(9), requested: true, .. })), "{exited:?}");
    }
}
