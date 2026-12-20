use std::io;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use process::GroupGuard;
use tokio::io::BufReader;
use tokio::process::{Child, ChildStdin, ChildStdout};
use tokio::sync::{mpsc, oneshot, watch};
use tracing::{info, warn};

use crate::lines::{Action, Answer, Started, read_line, write_line};

/// How long a helper gets for each thing it's asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// To start its driver, make the chat's display and say it's ready. A chat's first action starts its helper, so
    /// this and [`Limits::action`] together end inside the 60 seconds Claude gives that call, with the worker's wait
    /// for its hub to allow the call.
    pub start: Duration,
    /// For each action, from when it's written. It ends inside the 60 seconds Claude gives a tool call, as
    /// `docs/reference/claude-cli.md` says, so the agent hears why, unless its call waited behind the chat's others.
    pub action: Duration,
    /// To exit once its input closes.
    pub end: Duration,
}

impl Limits {
    pub const PRODUCT: Self =
        Self { start: Duration::from_secs(20), action: Duration::from_secs(30), end: Duration::from_secs(5) };
}

#[derive(Debug, thiserror::Error)]
pub enum Failed {
    #[error("the chat's helper couldn't be started: {0}")]
    Spawn(#[source] io::Error),
    /// It said it can't use apps, saying why.
    #[error("{0}")]
    Refused(String),
    /// It was ended, since it didn't answer within the limit.
    #[error("the app didn't answer within {} seconds, so Roundhouse ended the chat's helper", .0.as_secs())]
    Unanswered(Duration),
    /// The caller withdrew the action before its turn.
    #[error("the queued action was withdrawn before it reached the helper")]
    Withdrawn,
    /// It had ended, or ended without answering.
    #[error("the chat's helper had ended")]
    Gone,
    #[error("the chat's helper wrote what it can't: {0}")]
    Garbled(String),
}

/// Dropping it closes the helper's input, which it exits at, and ends its process group if it hasn't within
/// [`Limits::end`].
pub struct Helper {
    calls: mpsc::UnboundedSender<Call>,
    gone: watch::Receiver<bool>,
}

struct Call {
    action: Action,
    valid: Box<dyn FnOnce() -> bool + Send>,
    answer: oneshot::Sender<Result<Answer, Failed>>,
}

impl Helper {
    /// Starts `command` as the leader of a new process group, and returns once it says it's ready. Its PID goes in
    /// `record` while it runs, so that what ends a killed worker's processes ends it too.
    pub async fn start(
        command: std::process::Command,
        limits: Limits,
        record: Option<PathBuf>,
    ) -> Result<Self, Failed> {
        let mut command = tokio::process::Command::from(command);
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit()).kill_on_drop(true);
        process::own_group(command.as_std_mut());
        let mut child = command.spawn().map_err(Failed::Spawn)?;
        let (Some(pid), Some(input), Some(output)) = (child.id(), child.stdin.take(), child.stdout.take()) else {
            return Err(Failed::Gone);
        };
        let group = GroupGuard::new(pid, record);
        let mut running = Running { child, pid, input, output: BufReader::new(output), group };
        match tokio::time::timeout(limits.start, running.read::<Started>()).await {
            Ok(Ok(Started::Ready)) => {}
            Ok(Ok(Started::Failed { why })) => {
                return Err(running.end(Ending::Stopped, limits, Failed::Refused(why)).await);
            }
            Ok(Err(failed)) => return Err(running.end(Ending::Stopped, limits, failed).await),
            Err(_) => return Err(running.end(Ending::Stopped, limits, Failed::Unanswered(limits.start)).await),
        }
        info!(name: "computer.helper_started", pid, "Started a chat's helper");
        let (calls, asked) = mpsc::unbounded_channel();
        let (says_gone, gone) = watch::channel(false);
        tokio::spawn(running.serve(asked, limits, says_gone));
        Ok(Self { calls, gone })
    }

    /// Waits for the actions asked before it to be answered, and for this one up to [`Limits::action`]. Dropping it
    /// before the helper is given it means it's never given, and after, that the answer goes unread.
    pub async fn act(&self, action: Action) -> Result<Answer, Failed> {
        self.enqueue(action, || true).await
    }

    /// Queue an action now. Check it after earlier actions finish, just before writing to the
    /// helper. Once written, it can take effect even if the caller goes away.
    pub fn enqueue(
        &self,
        action: Action,
        valid: impl FnOnce() -> bool + Send + 'static,
    ) -> impl Future<Output = Result<Answer, Failed>> {
        let (answer, answered) = oneshot::channel();
        // Dropping the sender on a failed send also wakes the receiver.
        drop(self.calls.send(Call { action, valid: Box::new(valid), answer }));
        async move { answered.await.unwrap_or(Err(Failed::Gone)) }
    }

    /// It has exited or been ended, so each action from now on fails with [`Failed::Gone`], and the chat needs another.
    pub fn is_gone(&self) -> bool {
        *self.gone.borrow()
    }
}

struct Running {
    child: Child,
    pid: u32,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    group: GroupGuard,
}

/// Why the helper ends.
enum Ending {
    /// Nothing will ask it anything more, so its input closes, and it exits by itself.
    Asked,
    /// It exited by itself.
    Exited,
    /// It went over a limit, or wrote what it can't, so it's ended at once.
    Stopped,
}

impl Running {
    async fn serve(mut self, mut asked: mpsc::UnboundedReceiver<Call>, limits: Limits, gone: watch::Sender<bool>) {
        let ending = loop {
            let call = tokio::select! {
                call = asked.recv() => match call {
                    Some(call) => call,
                    None => break Ending::Asked,
                },
                _ = self.child.wait() => break Ending::Exited,
            };
            // Its caller gave up while it waited its turn, so the app isn't asked to do what the agent was told failed.
            if call.answer.is_closed() {
                continue;
            }
            if !(call.valid)() {
                drop(call.answer.send(Err(Failed::Withdrawn)));
                continue;
            }
            match tokio::time::timeout(limits.action, self.exchange(&call.action)).await {
                Ok(Ok(answer)) => drop(call.answer.send(Ok(answer))),
                Ok(Err(failed)) => {
                    drop(call.answer.send(Err(failed)));
                    break Ending::Stopped;
                }
                Err(_) => {
                    warn!(name: "computer.helper_unanswered", pid = self.pid, "A chat's helper didn't answer in time");
                    drop(call.answer.send(Err(Failed::Unanswered(limits.action))));
                    break Ending::Stopped;
                }
            }
        };
        // First, so a call asked from now on fails at once rather than waiting for the helper to go.
        gone.send_replace(true);
        drop(asked);
        self.end(ending, limits, ()).await;
    }

    async fn exchange(&mut self, action: &Action) -> Result<Answer, Failed> {
        write_line(&mut self.input, action).await.map_err(|_| Failed::Gone)?;
        self.read().await
    }

    async fn read<T: serde::de::DeserializeOwned>(&mut self) -> Result<T, Failed> {
        match read_line(&mut self.output).await {
            Ok(Some(read)) => read.map_err(|e| Failed::Garbled(e.to_string())),
            Ok(None) | Err(_) => Err(Failed::Gone),
        }
    }

    /// Returns `then`, once the helper and the record of it have gone.
    async fn end<T>(self, ending: Ending, limits: Limits, then: T) -> T {
        let Self { mut child, pid, input, output, group } = self;
        drop(output);
        match ending {
            Ending::Asked => {
                drop(input);
                if tokio::time::timeout(limits.end, child.wait()).await.is_ok() {
                    group.finished();
                } else {
                    warn!(name: "computer.helper_not_stopped", pid, "A chat's helper didn't exit, so it's being ended");
                    drop(group);
                }
            }
            Ending::Exited => group.finished(),
            Ending::Stopped => drop(group),
        }
        let _ = child.wait().await;
        info!(name: "computer.helper_ended", pid, "A chat's helper ended");
        then
    }
}
