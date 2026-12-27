//! What the chat's log says of a command, which is all that's left of one once this hub goes.

use std::sync::Arc;

use protocol::client::ApiError;
use protocol::computer::{CommandResult, End, Output, Refusal};
use protocol::event::{CommandEnd, EventBody, Printed};
use protocol::model::SessionId;
use tokio::sync::watch;

use super::kept::{Command, Ran};
use crate::hub::Hub;
use crate::session::{LiveSession, Origin};

impl Hub {
    /// Carries out `run`, telling the chat's log how far it gets.
    pub(super) async fn recording(
        &self,
        command: &Command,
        run: impl Future<Output = Result<Ran, Refusal>>,
        mut chat_stops: watch::Receiver<()>,
    ) -> Result<Ran, Refusal> {
        let again = self.record_asked(command).await?;
        let mut run = std::pin::pin!(run);
        let mut started = false;
        let ran = loop {
            tokio::select! {
                ran = &mut run => break ran.unwrap_or_else(Ran::Refused),
                () = command.runs(), if !started => {
                    started = true;
                    self.record_started(command).await;
                }
                Ok(()) = chat_stops.changed() => {
                    command.stop.send_replace(true);
                }
            }
        };
        // One can end before it's seen to run.
        if !started && ran.started() {
            self.record_started(command).await;
        }
        self.record_ended(command, &ran, again).await;
        Ok(ran)
    }

    fn chat_of(&self, command: &Command) -> Option<Arc<LiveSession>> {
        self.sessions.lock().live.get(&command.chat).cloned()
    }

    /// Comes before anything else is done about it, so nothing runs that the chat doesn't show. Answers whether an
    /// agent has asked for it before, such as of the last hub.
    async fn record_asked(&self, command: &Command) -> Result<bool, Refusal> {
        let (chat, id): (SessionId, _) = (command.chat.clone(), command.id.clone());
        let unrecorded = |_: ApiError| Refusal::ChatUnavailable;
        if self.blocking(move |store| store.has_command(&chat, &id)).await.map_err(unrecorded)? {
            return Ok(true);
        }
        let session = self.chat_of(command).ok_or(Refusal::ChatUnavailable)?;
        let asked =
            EventBody::CommandAsked { id: command.id.clone(), on: command.on.clone(), command: command.line.clone() };
        session.record(Origin::Hub, asked, None).await.map_err(unrecorded)?;
        Ok(false)
    }

    async fn record_started(&self, command: &Command) {
        let (Some(session), Some(folder)) = (self.chat_of(command), command.folder.get()) else { return };
        let started = EventBody::CommandStarted { id: command.id.clone(), folder: folder.clone() };
        session.record_or_log(Origin::Hub, started).await;
    }

    async fn record_ended(&self, command: &Command, ran: &Ran, again: bool) {
        let Some(session) = self.chat_of(command) else { return };
        let (end, printed) = match ran {
            // It may have run the first time, whatever stopped it this time.
            Ran::Refused(_) | Ran::Stopped if again => (CommandEnd::Lost { started: false }, Printed::default()),
            Ran::Finished(_) | Ran::Refused(_) | Ran::Stopped | Ran::LostAfterStart => ran.recorded(),
        };
        let ended = EventBody::CommandEnded { id: command.id.clone(), end, printed };
        session.record_or_log(Origin::Hub, ended).await;
    }
}

impl Ran {
    fn recorded(&self) -> (CommandEnd, Printed) {
        let end = match self {
            Self::Finished(CommandResult { end, stdout, stderr, truncated }) => {
                let printed = Printed { stdout: text(stdout), stderr: text(stderr), truncated: *truncated };
                return (ended(end), printed);
            }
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
