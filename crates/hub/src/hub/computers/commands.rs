//! Commands agents run on connected clients. Each goes on apart from the call that asked for it, which answers with
//! its result or an ID to watch it by.

use std::sync::Arc;
use std::time::Duration;

use protocol::computer::{
    ClientCommand, CommandContext, CommandExecutorClient, CommandSpec, JobReply, MAX_COMMAND_TIME, Refusal,
};
use protocol::model::{AskKey, ClientDevice, DeviceId, SessionId};
use rrpc_jobs::Job;
use tokio::time::{Instant, timeout};
use tracing::Instrument as _;

use super::Asking;
use super::calling::job_id;
use super::kept::{Command, CommandState, CommandView, KEPT, Ran};
use super::offers::Offered;
use crate::hub::Hub;

/// The shortest any agent's CLI waits for a tool is 60 seconds, and the worker needs some of it.
const ANSWER_WITHIN: Duration = Duration::from_secs(45);

pub(in crate::hub) struct CommandAsked {
    pub(in crate::hub) device: DeviceId,
    pub(in crate::hub) command: String,
    pub(in crate::hub) folder: Option<String>,
    pub(in crate::hub) reason: String,
}

impl Hub {
    /// Returns once it's done, or after a while with how it stands.
    pub(in crate::hub) async fn run_on_computer(
        self: &Arc<Self>,
        asking: Asking,
        key: &AskKey,
        asked: CommandAsked,
    ) -> Result<CommandView, Refusal> {
        let until = Instant::now() + ANSWER_WITHIN;
        let session = self.still_running(&asking)?;
        let job = job_id(&asking.chat, key, &asked)?;
        let CommandAsked { device, command, folder, reason } = asked;
        let id = uuid::Uuid::from_bytes(job.run().id).to_string();
        let offered = self.computers.offers.of(&device)?;
        let starting = Command::new(asking.chat.clone(), offered.device(), command);
        let (command, first) = self.computers.commands.add(&id, starting)?;
        if first {
            let (hub, running) = (Arc::clone(self), Arc::clone(&command));
            let mut chat_stops = session.stops.subscribe();
            drop(session);
            // It ends with the command, which its computer limits, or once that computer has been gone too long.
            let work = async move {
                let ran = async {
                    let run = hub.run_command(&asking, &offered, job, &running, folder, reason);
                    run.await.unwrap_or_else(Ran::Refused)
                };
                let mut ran = std::pin::pin!(ran);
                let ran = loop {
                    tokio::select! {
                        ran = &mut ran => break ran,
                        Ok(()) = chat_stops.changed() => {
                            running.stop.send_replace(true);
                        }
                    }
                };
                hub.computers.commands.finish(&running, ran);
            };
            tokio::spawn(work.in_current_span());
        }
        command.done(until).await;
        Ok(command.view(&id))
    }

    async fn run_command(
        &self,
        asking: &Asking,
        offered: &Offered,
        job: Job<ClientCommand>,
        running: &Command,
        folder: Option<String>,
        reason: String,
    ) -> Result<Ran, Refusal> {
        let target = offered.target.clone();
        let executor = CommandExecutorClient::new(offered.client.clone());
        let folder = executor.resolve_folder(target.clone(), folder).await.map_err(|_| Refusal::NotConnected)??;
        let _ = running.folder.set(folder.to_string());
        if !self.already_allowed(&asking.chat, &target).await? {
            let allowed = self.ask_person(asking, offered, running, folder.to_string(), reason).await;
            if *running.stop.borrow() {
                return Ok(Ran::Stopped);
            }
            allowed.map_err(|refusal| self.computers.offers.instead_of(refusal, &target))?;
        }
        // The agent can have been replaced, or the computer's access taken away, while a person decided.
        self.still_running(asking)?;
        let offered = self.computers.offers.still(&target)?;
        if *running.stop.borrow() {
            return Ok(Ran::Stopped);
        }
        running.state.send_replace(CommandState::Starting);
        let cx = CommandContext { target: target.clone(), chat: asking.chat.clone(), run: asking.run };
        let spec = CommandSpec { command: running.line.clone(), cwd: folder };
        let started = CommandExecutorClient::new(offered.client.clone()).start(cx, job, spec).await;
        match started {
            Ok(Ok(JobReply::Finished(result))) => return Ok(Ran::Finished(result)),
            Ok(Err(refusal)) => return Err(refusal),
            Err(rrpc::Error::Conflict) => return Err(Refusal::TargetChanged),
            // It can have started all the same, so it's looked up and never sent again.
            Ok(Ok(JobReply::Started(_))) | Err(_) => {}
        }
        let known = MAX_COMMAND_TIME.saturating_add(KEPT);
        let ended = self.computers.offers.ended(&target, job, running);
        match timeout(known, ended).await {
            Ok(Some(result)) => Ok(Ran::Finished(result)),
            _ if matches!(*running.state.borrow(), CommandState::Running | CommandState::Reconnecting) => {
                Ok(Ran::LostAfterStart)
            }
            _ => Err(Refusal::OutcomeUnknown),
        }
    }

    /// Waits a while for it to end. `None` for one that isn't this chat's, or that's no longer kept.
    pub(in crate::hub) async fn computer_command(&self, chat: &SessionId, id: &str) -> Option<CommandView> {
        let command = self.computers.commands.of(chat, id)?;
        command.done(Instant::now() + ANSWER_WITHIN).await;
        Some(command.view(id))
    }

    pub(in crate::hub) async fn stop_computer_command(&self, chat: &SessionId, id: &str) -> Option<CommandView> {
        let command = self.computers.commands.of(chat, id)?;
        command.stop.send_replace(true);
        command.done(Instant::now() + ANSWER_WITHIN).await;
        Some(command.view(id))
    }

    /// What this chat's agent could use now, and which of them the prompt it's working on came from.
    pub(in crate::hub) fn computers_offered(&self, chat: &SessionId) -> Vec<ComputerOffered> {
        let session = self.sessions.lock().live.get(chat).cloned();
        let from = session.and_then(|session| session.prompted_from());
        let offered = |offered: Arc<Offered>| ComputerOffered {
            here: from.as_ref().is_some_and(|from| from.id == offered.target.device),
            device: offered.device(),
        };
        self.computers.offers.all().into_iter().map(offered).collect()
    }
}

pub(in crate::hub) struct ComputerOffered {
    pub(in crate::hub) device: ClientDevice,
    /// The prompt being worked on was sent from it.
    pub(in crate::hub) here: bool,
}
