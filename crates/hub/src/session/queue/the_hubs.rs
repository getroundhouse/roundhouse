//! The hub sends its own prompts and steers from another chat at the receiving agent's next
//! chance: at once, steering the turn it's on, or starting one. Only a held queue keeps it there, or an approval the
//! agent waits on the person to answer, which an agent may refuse a prompt for. Then it goes once the approval is
//! answered, or with the rest of the queue once the turn ends. A message queued for a separate turn
//! stays in place when an approval is answered.

use protocol::model::QueuedPrompt;
use tracing::{error, warn};

use super::super::conversation::Sending;
use super::super::{Command, LiveSession, LiveState};

impl LiveSession {
    /// After whatever was asked before. It never waits, so it can be asked while recording.
    pub(crate) fn send_the_hubs_soon(&self) {
        if let Err(e) = self.commands.try_send(Command::SendTheHubs) {
            warn!(
                name: "queue.hubs_unasked",
                session_id = %self.id,
                error = %e,
                "Couldn't ask for the prompts the hub queued to be sent"
            );
        }
    }

    /// Sends each prompt the hub queued, in order, until the agent can't take them, which each is decided on as it's
    /// recorded.
    pub(in super::super) async fn send_the_hubs(&self) {
        let Ok(hub) = self.hub() else { return };
        let to_deliver = {
            let _no_changes_meanwhile = self.queue_lock.lock().await;
            let id = self.id.clone();
            let queued = match hub.blocking(move |store| store.queue(&id)).await {
                Ok(queued) => queued,
                Err(e) => {
                    return error!(name: "queue.unread", session_id = %self.id, error = %e, "Couldn't read the queue");
                }
            };
            let mut to_deliver = Vec::new();
            for prompt in queued.into_iter().filter(QueuedPrompt::steers) {
                match self.send_from_queue(&hub, prompt, Sending::TheHubs).await {
                    Ok(seq) => to_deliver.extend(seq),
                    // Whatever lets it take them again sends them then.
                    Err(_) if !self.state.lock().takes_the_hubs() => break,
                    Err(e) => {
                        warn!(
                            name: "queue.hubs_unsent",
                            session_id = %self.id,
                            error = e.message,
                            "Couldn't send a prompt the hub queued"
                        );
                        break;
                    }
                }
            }
            to_deliver
        };
        for seq in to_deliver {
            self.hand_over_line(seq).await;
        }
    }
}

impl LiveState {
    pub(in super::super) fn takes_the_hubs(&self) -> bool {
        !self.progress.queue.is_held() && self.progress.approvals.is_empty() && self.is_open()
    }
}
