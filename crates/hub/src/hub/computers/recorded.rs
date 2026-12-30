//! What the chat's log says of a command, which is all that's left of one once this hub goes.

use protocol::computer::{CommandResult, End, Output, Refusal};
use protocol::event::{CommandEnd, EventBody, Printed};
use tokio::sync::watch;

use super::kept::{Command, Ran};
use crate::scheduling::SchedulerHandle;

impl Command {
    /// Keeps the chat resident through the last event, even if it closes while the command is stopping.
    pub(super) async fn recording(
        &self,
        chat: &SchedulerHandle,
        run: impl Future<Output = Result<Ran, Refusal>>,
        mut chat_stops: watch::Receiver<()>,
    ) -> Result<Ran, Refusal> {
        let asked = EventBody::CommandAsked { id: self.id.clone(), on: self.on.clone(), command: self.line.clone() };
        // Nothing runs until the chat shows the command.
        let first = self.record(chat, asked).await?;
        let mut run = std::pin::pin!(run);
        let mut started = false;
        let ran = loop {
            tokio::select! {
                // Apply a pending Stop before polling the work that can start the command.
                biased;
                Ok(()) = chat_stops.changed() => {
                    self.stop.send_replace(true);
                }
                () = self.runs(), if !started => {
                    started = true;
                    self.record_started(chat).await;
                }
                ran = &mut run => break ran.unwrap_or_else(Ran::Refused),
            }
        };
        // One can end before it's seen to run.
        if !started && ran.started() {
            self.record_started(chat).await;
        }
        let (end, printed) = ran.recorded(first);
        let ended = EventBody::CommandEnded { id: self.id.clone(), end, printed };
        let _ = self.record(chat, ended).await;
        Ok(ran)
    }

    async fn record_started(&self, chat: &SchedulerHandle) {
        let Some(folder) = self.folder.get() else { return };
        let started = EventBody::CommandStarted { id: self.id.clone(), folder: folder.clone() };
        let _ = self.record(chat, started).await;
    }

    async fn record(&self, chat: &SchedulerHandle, body: EventBody) -> Result<bool, Refusal> {
        chat.change(move |store, schedule| store.record_command(schedule, &body)).await.map_err(|error| {
            tracing::error!(name: "chat.event_unrecorded", chat_id = %self.chat, %error, "Couldn't record an event");
            Refusal::ChatUnavailable
        })
    }
}

impl Ran {
    fn recorded(&self, first: bool) -> (CommandEnd, Printed) {
        let end = match self {
            Self::Finished(CommandResult { end, stdout, stderr, truncated }) => {
                let printed = Printed { stdout: text(stdout), stderr: text(stderr), truncated: *truncated };
                return (ended(end), printed);
            }
            // It may have run the first time, whatever stopped it this time.
            Self::Refused(_) | Self::Stopped if !first => CommandEnd::Lost { started: false },
            Self::Stopped => CommandEnd::CalledOff,
            Self::LostAfterStart => CommandEnd::Lost { started: true },
            Self::Refused(Refusal::OutcomeUnknown) => CommandEnd::Lost { started: false },
            Self::Refused(refusal) => CommandEnd::Refused { refusal: *refusal },
        };
        (end, Printed::default())
    }
}

fn ended(end: &End) -> CommandEnd {
    match end {
        End::Exit(status) => CommandEnd::Exited { status: *status },
        End::Signalled => CommandEnd::Stopped,
        End::TimedOut => CommandEnd::TimedOut,
        End::LaunchFailed(why) => CommandEnd::LaunchFailed { why: why.clone() },
        End::Unknown => CommandEnd::Unknown,
    }
}

fn text(output: &Output) -> String {
    String::from_utf8_lossy(output.as_slice()).into_owned()
}
