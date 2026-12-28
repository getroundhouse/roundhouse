use protocol::computer::{Answer, Asked, ClientTarget, Grant, Refusal};
use protocol::model::{ApprovalId, SessionId};

use super::kept::{Command, CommandState};
use super::offers::Offered;
use crate::hub::{Hub, new_id};
use crate::scheduling::{RunCaller, SessionHandle};

pub(super) struct Asking {
    pub(super) chat: SessionHandle,
    pub(super) from: RunCaller,
}

impl Hub {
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
        match asking.chat.ask_about_computer(asking.from, id, about, (asked, hub, why), gone).await? {
            Answer::Deny => return Err(Refusal::Declined),
            Answer::RunOnce => return Ok(()),
            Answer::CommandsForChat => {}
        }
        let grant = Grant {
            id: new_id().into(),
            chat: running.chat.clone(),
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
