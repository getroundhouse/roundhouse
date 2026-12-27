use std::sync::Arc;

use protocol::computer::{Answer, Asked, ClientTarget, Grant, Refusal};
use protocol::model::{ApprovalId, RunId, SessionId};

use super::kept::{Command, CommandState};
use super::offers::Offered;
use crate::hub::{Hub, new_id};
use crate::session::LiveSession;
use crate::worker_link::WorkerLink;

pub(in crate::hub) struct Asking {
    pub(super) chat: SessionId,
    pub(super) run: RunId,
}

impl Hub {
    pub(in crate::hub) fn asking_from(&self, link: &WorkerLink, chat: &SessionId) -> Result<Asking, Refusal> {
        let session = self.sessions.lock().live.get(chat).cloned().ok_or(Refusal::ChatUnavailable)?;
        let run = session.run_on(link.id).ok_or(Refusal::ChatUnavailable)?;
        Ok(Asking { chat: chat.clone(), run })
    }

    /// Check again after waiting for the computer or the person. The chat can have a different agent by then.
    pub(super) fn still_running(&self, asking: &Asking) -> Result<Arc<LiveSession>, Refusal> {
        let session = self.sessions.lock().live.get(&asking.chat).cloned().ok_or(Refusal::ChatUnavailable)?;
        let worker = self.running_worker(&session.workspace_id).ok_or(Refusal::ChatUnavailable)?;
        if session.runs_on(worker.id, asking.run) { Ok(session) } else { Err(Refusal::ChatUnavailable) }
    }

    pub(super) async fn already_allowed(&self, chat: &SessionId, target: &ClientTarget) -> Result<bool, Refusal> {
        let (chat, target) = (chat.clone(), target.clone());
        self.blocking(move |store| store.computer_allows(&chat, &target)).await.map_err(|_| Refusal::Expired)
    }

    pub(super) async fn ask_person(
        &self,
        asking: &Asking,
        offered: &Offered,
        running: &Command,
        cwd: String,
        why: String,
    ) -> Result<(), Refusal> {
        let session = self.still_running(asking)?;
        let id = ApprovalId::for_computer(&new_id());
        let asked = Asked::Run { on: offered.device(), command: running.line.clone(), cwd };
        let hub = self.this_machine().await;
        let gone = async {
            tokio::select! {
                () = offered.gone() => {}
                () = running.stopped() => {}
            }
        };
        running.state.send_replace(CommandState::WaitingForPerson);
        let about = running.id.clone();
        match session.ask_about_computer(asking.run, id, about, (asked, hub, why), gone).await? {
            Answer::Deny => return Err(Refusal::Declined),
            Answer::RunOnce => return Ok(()),
            Answer::CommandsForChat => {}
        }
        let grant = Grant {
            id: new_id().into(),
            chat: asking.chat.clone(),
            device: offered.target.device.clone(),
            computer: offered.name.clone(),
        };
        let access = offered.target.access.clone();
        match self.blocking(move |store| store.allow_on_computer(&grant, &access)).await {
            Ok(true) => Ok(()),
            Ok(false) => Err(Refusal::ChatUnavailable),
            Err(_) => Err(Refusal::Expired),
        }
    }
}
