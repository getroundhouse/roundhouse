use std::sync::Arc;

use protocol::capability::approvals::Asks;
use protocol::client::reader::{Body, Command, Document};
use protocol::client::window::Window;
use protocol::computer::{Answer, ComputerAccessClient, ComputerRequest, Refusal};
use protocol::event::EventBody;
use protocol::model::{ApprovalId, ClientDevice, Seq, SessionId};
use protocol::prompt::Prompt;
use tokio::runtime::Handle;

use super::super::{CommandAsked, CommandState, CommandView, Ran};
use super::Desk;
use crate::hub::Hub;
use crate::hub::stand_in_workers::{Asked, a_chat, hub_with_stand_in_workers, the_agent_says};
use crate::scheduling::RunCaller;

/// A hub with a chat whose agent is on a turn.
pub(super) struct Working {
    pub(super) hub: Arc<Hub>,
    pub(super) asked: Arc<Asked>,
    pub(super) chat: SessionId,
    _dir: tempfile::TempDir,
}

impl Working {
    pub(super) async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = hub_with_stand_in_workers(dir.path());
        let (_, chat) = a_chat(&hub).await;
        on_a_turn(&hub, &asked, &chat.id).await;
        Self { hub, asked, chat: chat.id, _dir: dir }
    }

    /// Captures the caller now, so the test can let the call reach the hub late.
    pub(super) fn run(
        &self,
        key: &str,
        on: &Desk,
        command: &str,
    ) -> impl Future<Output = Result<CommandView, Refusal>> + use<> {
        let from = RunCaller::for_chat(&self.hub, &self.chat);
        let asked = CommandAsked {
            device: on.key.into(),
            command: command.to_owned(),
            folder: Some(on.home().to_str().unwrap().to_owned()),
            reason: "To check it".to_owned(),
        };
        let (hub, chat, key) = (self.hub.clone(), self.chat.clone(), key.into());
        async move { hub.run_on_computer(&chat, from, &key, asked).await }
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

    /// As they appear in the chat, oldest first.
    pub(super) fn items(&self) -> Vec<Command> {
        let document = Document { chat: self.chat.clone(), child: None };
        let read = self.hub.store.subscription_batch(&document, Window::LATEST, Seq::default(), None).unwrap();
        read.items
            .into_iter()
            .filter_map(|item| {
                let Body::Command(command) = item.body else { return None };
                Some(*command)
            })
            .collect()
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
    let selection = protocol::prompt::ModelSelection::execution(&hub.session_get(chat.clone()).await.unwrap());
    let prompt = Prompt::new("work").with_selection(selection);
    let sent = hub
        .submit_prompt(chat.clone(), "work".into(), prompt, crate::scheduling::Timing::Now, Some(&from))
        .await
        .unwrap();
    let seq = sent.at.unwrap();
    the_agent_says(hub, asked, chat, [EventBody::PromptTaken { prompt: seq }]).await;
}

pub(super) fn refused(view: Result<CommandView, Refusal>) -> Refusal {
    let view = view.expect("a command it kept");
    let CommandState::Done(Ran::Refused(refusal)) = view.state else { panic!("not refused: {:?}", view.state) };
    refusal
}
