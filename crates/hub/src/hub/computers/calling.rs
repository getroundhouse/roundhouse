//! A lost reply can mean a command started. Look it up by its job ID without submitting it again.

use protocol::computer::{ClientCommand, ClientTarget, CommandResult, Refusal};
use protocol::model::{AskKey, SessionId};
use rrpc::Admission;
use rrpc_jobs::{Job, JobsClient, Phase};
use uuid::Uuid;

use super::CommandAsked;
use super::kept::{Command, CommandState};
use super::offers::Offers;

/// A link that keeps failing without ever closing would otherwise be asked for ever.
const LOOKS: usize = 20;

/// Repeating a call watches the same job. Reusing a key for a different command or target starts a new one.
pub(super) fn job_id(chat: &SessionId, key: &AskKey, asked: &CommandAsked) -> Result<Job<ClientCommand>, Refusal> {
    let inputs = (&asked.device, &asked.command, &asked.folder);
    let bytes = rrpc::encode((chat, key.as_str(), inputs)).map_err(|_| Refusal::Unsupported)?;
    Ok(Job::from_id(Uuid::new_v5(&Uuid::NAMESPACE_OID, &bytes).into_bytes()))
}

impl Offers {
    /// What a job ended with, however often its computer disconnects on the way.
    pub(super) async fn ended(
        &self,
        target: &ClientTarget,
        job: Job<ClientCommand>,
        running: &Command,
    ) -> Option<CommandResult> {
        for _ in 0..LOOKS {
            let offered = self.back(target).await.ok()?;
            let client = JobsClient::new(offered.client.clone());
            // Each connection picks up a pending stop. Only the job's status can say how it ended.
            let outcome = tokio::select! {
                outcome = watched(&client, job, running) => outcome,
                () = stops(&client, job, running) => return None,
            };
            if let Ok(outcome) = outcome {
                return outcome;
            }
            if matches!(*running.state.borrow(), CommandState::Running) {
                running.state.send_replace(CommandState::Reconnecting);
            }
        }
        None
    }
}

/// A cancel RPC has its own deadline. A lost reply leaves the status watch and further stop requests intact.
async fn stops(client: &JobsClient, job: Job<ClientCommand>, running: &Command) {
    let mut stop = running.stop.subscribe();
    if *stop.borrow() {
        stop.mark_changed();
    }
    while stop.changed().await.is_ok() {
        let _ = job.cancel(client).await;
    }
}

/// Watches a job to its end. One the computer no longer has is lost for good.
async fn watched(
    client: &JobsClient,
    job: Job<ClientCommand>,
    running: &Command,
) -> rrpc::Result<Option<CommandResult>> {
    let Admission::Accepted(mut watch) = job.status(client).watch().await? else {
        return Ok(None);
    };
    let mut phase = watch.initial.phase.clone();
    loop {
        match phase {
            Phase::Finished(result) => return Ok(Some(result)),
            Phase::Cancelled | Phase::Lost => return Ok(None),
            Phase::Running(()) => {
                running.state.send_replace(CommandState::Running);
            }
            Phase::Accepted | Phase::Cancelling => {}
        }
        phase = watch.next().await?.phase;
    }
}
