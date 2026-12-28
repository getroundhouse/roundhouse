use std::sync::Arc;

use protocol::capability::approvals::Asks;
use protocol::client::reader::{Body, CommandState as State, Document};
use protocol::client::window::Window;
use protocol::computer::{Answer, ComputerAccessClient, ComputerRequest, Refusal};
use protocol::event::{CommandEnd, EventBody};
use protocol::model::{ApprovalId, ClientDevice, Seq, SessionId, Workspace};
use protocol::prompt::Prompt;
use tokio::runtime::Handle;

use super::super::{Asking, CommandAsked, CommandView};
use super::Desk;
use crate::hub::Hub;
use crate::hub::stand_in_workers::{Asked, a_chat, hub_with_stand_in_workers, opened, the_agent_says};

/// A hub with a chat whose agent is on a turn.
pub(super) struct Working {
    pub(super) hub: Arc<Hub>,
    pub(super) asked: Arc<Asked>,
    pub(super) workspace: Workspace,
    pub(super) chat: SessionId,
    _dir: tempfile::TempDir,
}

impl Working {
    pub(super) async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = hub_with_stand_in_workers(dir.path());
        let (workspace, chat) = a_chat(&hub).await;
        on_a_turn(&hub, &asked, &chat.id).await;
        Self { hub, asked, workspace, chat: chat.id, _dir: dir }
    }

    pub(super) fn asking(&self) -> Asking {
        let link = self.hub.running_worker(&self.workspace.id).unwrap();
        self.hub.asking_from(&link, &self.chat).unwrap()
    }

    pub(super) async fn run(&self, key: &str, on: &Desk, command: &str) -> Result<CommandView, Refusal> {
        self.run_from(self.asking(), key, on, command).await
    }

    pub(super) async fn run_from(
        &self,
        asking: Asking,
        key: &str,
        on: &Desk,
        command: &str,
    ) -> Result<CommandView, Refusal> {
        let asked = CommandAsked {
            device: on.key.into(),
            command: command.to_owned(),
            folder: Some(on.home().to_str().unwrap().to_owned()),
            reason: "To check it".to_owned(),
        };
        self.hub.run_on_computer(asking, &key.into(), asked).await
    }

    /// Everything a person has been asked, and how each was answered, oldest first.
    pub(super) fn requests(&self) -> Vec<(ApprovalId, ComputerRequest, Option<Settled>)> {
        let mut requests: Vec<(ApprovalId, ComputerRequest, Option<Settled>)> = Vec::new();
        for event in self.hub.store.read_events(&self.chat, Seq::FIRST, 1000, u64::MAX, false).unwrap() {
            if let EventBody::ApprovalRequested { approval_id, request, .. } = event.body {
                if let Asks::Computer { request } = request.asks {
                    requests.push((approval_id, request, None));
                }
            } else if let EventBody::ApprovalResolved { approval_id, decision, .. } = event.body
                && let Some(request) = requests.iter_mut().find(|(id, ..)| *id == approval_id)
            {
                request.2 = Some(if decision.is_some() { Settled::Answered } else { Settled::Withdrawn });
            }
        }
        requests
    }

    /// How the chat's item for each command says it ended, oldest first, and the folder it says.
    pub(super) fn items(&self) -> Vec<(Option<CommandEnd>, Option<String>)> {
        let document = Document { chat: self.chat.clone(), child: None };
        let read = self.hub.store.subscription_batch(&document, Window::LATEST, Seq::default(), None).unwrap();
        let commands = read.items.iter().filter_map(|item| {
            let Body::Command(command) = &item.body else { return None };
            let end = if let State::Ended(ended) = &command.state { Some(ended.end.clone()) } else { None };
            Some((end, command.folder.clone()))
        });
        commands.collect()
    }

    /// Waits for a person to be asked something nobody has answered.
    pub(super) async fn waiting(&self) -> (ApprovalId, ComputerRequest) {
        let open = || {
            let open = self.requests().into_iter().find(|(.., settled)| settled.is_none());
            open.map(|(id, request, _)| (id, request)).ok_or("nobody is being asked anything")
        };
        waiting::task::wait_ok(open).await
    }

    /// As a person at any client of the hub's does.
    pub(super) async fn answer(&self, id: &ApprovalId, answer: Answer) -> Result<(), Refusal> {
        let phone = ComputerAccessClient::new(self.hub.seven_for_test("phone", Handle::current()));
        phone.decide(self.chat.clone(), id.clone(), answer).await.unwrap()
    }

    #[cfg(unix)]
    pub(super) async fn says(&self, answer: Answer) {
        let (id, _) = self.waiting().await;
        self.answer(&id, answer).await.unwrap();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Settled {
    Answered,
    Withdrawn,
}

async fn on_a_turn(hub: &Arc<Hub>, asked: &Asked, chat: &SessionId) {
    let from = ClientDevice { id: "studio".into(), name: "Studio".into() };
    let (seq, _) = hub.session_prompt(chat.clone(), None, Prompt::new("work"), Some(from)).await.unwrap();
    waiting::task::wait("the agent to be given the prompt", || asked.prompts_given(chat).contains(&seq)).await;
    let spec = asked.launches(chat).pop().unwrap();
    the_agent_says(hub, asked, chat, [opened(&spec.start), EventBody::PromptTaken { prompt: seq }]).await;
}
