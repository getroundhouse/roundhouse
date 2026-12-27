//! Asking the person before an agent uses a computer. Only `ComputerAccess.decide` can allow one, so no worker event,
//! approval mode or other agent can.

use protocol::capability::approvals::{Asks, Request};
use protocol::computer::{Answer, Asked, ComputerRequest, Refusal};
use protocol::event::{About, EventBody};
use protocol::model::{ApprovalId, ClientDevice, ClientMessageId, CommandId, RunId, Seq};
use protocol::worker::PROJECT_REVIEW;
use tokio::sync::oneshot;
use tokio::time::timeout;

use super::record::Admitted;
use super::{LiveSession, LiveState, Origin};
use crate::hub::Edit;
use crate::store::{Appended, cancelled_approval};
use crate::worker_link::WorkerLinkId;

const QUEUED: usize = 64;

pub(super) struct Pending {
    asked: Asked,
    answer: oneshot::Sender<Answer>,
}

/// Which device the prompt being worked on was sent from. It isn't in the record, so an earlier hub's isn't known.
#[derive(Default)]
pub(super) struct PromptedFrom {
    current: Option<ClientDevice>,
    // A steer can wait until the next turn. Taking one from an unknown device clears "here".
    untaken: std::collections::HashMap<Seq, Option<ClientDevice>>,
    queued: Vec<(ClientMessageId, ClientDevice)>,
}

impl PromptedFrom {
    pub(super) fn queued(&mut self, prompt: ClientMessageId, device: &ClientDevice) {
        self.queued.retain(|(queued, _)| *queued != prompt);
        // One taken out of the queue leaves its device behind.
        if self.queued.len() == QUEUED {
            self.queued.remove(0);
        }
        self.queued.push((prompt, device.clone()));
    }

    pub(super) fn sent(
        &mut self,
        seq: Seq,
        prompt: Option<&ClientMessageId>,
        sending: super::conversation::Sending<'_>,
    ) {
        use super::conversation::Sending;

        let was_queued = prompt.and_then(|prompt| {
            let at = self.queued.iter().position(|(queued, _)| queued == prompt)?;
            Some(self.queued.swap_remove(at).1)
        });
        let device = if let Sending::Sent { device } = sending { device.cloned() } else { was_queued };
        self.untaken.insert(seq, device);
    }

    pub(super) fn settle(&mut self, body: &EventBody) {
        if let EventBody::PromptTaken { prompt } = body
            && let Some(device) = self.untaken.remove(prompt)
        {
            self.current = device;
        } else if let EventBody::PromptDropped { prompt } = body {
            self.untaken.remove(prompt);
        }
    }
}

impl LiveState {
    /// Whatever waits for a person's answer hears that none is coming.
    pub(super) fn withdraw_requests(&mut self, appended: &[&Appended], turn_ended: bool) {
        for item in appended {
            if let EventBody::ApprovalResolved { approval_id, decision: None, .. } = &item.event.body {
                self.project_changes.remove(approval_id);
                self.computer_requests.remove(approval_id);
            }
        }
        if turn_ended {
            self.computer_requests.clear();
        }
    }

    fn asks_for(&self, run: RunId) -> Result<(), Refusal> {
        if !self.is_open() || self.agent.is_none_or(|agent| agent.run != run) {
            return Err(Refusal::ChatUnavailable);
        }
        // A person can only be kept waiting by a turn, whose end is what withdraws the request.
        if self.progress.status.in_turn() { Ok(()) } else { Err(Refusal::Expired) }
    }
}

impl LiveSession {
    pub(crate) fn prompted_from(&self) -> Option<ClientDevice> {
        self.state.lock().prompted_from.current.clone()
    }

    /// The run whose agent `link`'s worker has, which is the one a tool call from it came from.
    pub(crate) fn run_on(&self, link: WorkerLinkId) -> Option<RunId> {
        let state = self.state.lock();
        state.agent.filter(|agent| agent.link == link && state.is_open()).map(|agent| agent.run)
    }

    /// Waits for a person's answer. The request lapses once `gone` ends, as when the computer disconnects, and with
    /// the turn or the agent that asked.
    pub(crate) async fn ask_about_computer(
        &self,
        run: RunId,
        id: ApprovalId,
        command: CommandId,
        (asked, hub, why): (Asked, String, String),
        gone: impl Future<Output = ()>,
    ) -> Result<Answer, Refusal> {
        let (answer, mut answered) = oneshot::channel();
        let request = ComputerRequest { asked: asked.clone(), hub, prompt_from: self.prompted_from() };
        let body = EventBody::ApprovalRequested {
            approval_id: id.clone(),
            request: Box::new(Request {
                asks: Asks::Computer { request },
                suggested: Vec::new(),
                always: true,
                why: Some(why),
            }),
            about: About::Command(command),
            asked_by: None,
        };
        {
            let _order = self.recording.lock().await;
            self.state.lock().asks_for(run)?;
            let recorded = self.record_in_order(Origin::Hub, body, None, |_| Ok(Admitted::default())).await;
            recorded.map_err(|_| Refusal::Expired)?;
            self.state.lock().computer_requests.insert(id.clone(), Pending { asked, answer });
        }
        let heard = tokio::select! {
            biased;
            heard = timeout(PROJECT_REVIEW, &mut answered) => heard.ok().and_then(Result::ok),
            () = gone => None,
        };
        if let Some(answer) = heard {
            return Ok(answer);
        }
        let open = |state: &LiveState| state.progress.approvals.contains_key(&id);
        self.record_if(Origin::Hub, cancelled_approval(id.clone()), open).await;
        // An answer already being recorded takes precedence. Remove any waiter left by a failed withdrawal.
        self.state.lock().computer_requests.remove(&id);
        answered.try_recv().map_err(|_| Refusal::Expired)
    }

    // Goes at client protocol 8. A legacy client can only deny a command.
    pub(super) async fn deny_computer_request(&self, id: &ApprovalId) -> Result<(), Refusal> {
        let _order = self.recording.lock().await;
        let resolved = self.computer_resolution(id, Answer::Deny).await?;
        let recorded = self.record_in_order(Origin::Hub, resolved, None, |_| Ok(Admitted::default())).await;
        recorded.map_err(|_| Refusal::Expired)?;
        self.deliver_computer_answer(id, Answer::Deny);
        Ok(())
    }

    pub(crate) async fn answer_about_computer(
        &self,
        id: &ApprovalId,
        edit: &Edit<'_>,
        answer: Answer,
    ) -> rrpc::Result<Result<(), Refusal>> {
        let _order = edit.read(self.recording.lock()).await?;
        let resolved = match edit.read(self.computer_resolution(id, answer)).await? {
            Ok(resolved) => resolved,
            Err(refusal) => return Ok(Err(refusal)),
        };
        self.record_client_answer(edit, resolved).await?;
        self.deliver_computer_answer(id, answer);
        Ok(Ok(()))
    }

    async fn computer_resolution(&self, id: &ApprovalId, answer: Answer) -> Result<EventBody, Refusal> {
        let fits = self.state.lock().computer_requests.get(id).map(|pending| answer.fits(&pending.asked));
        match fits {
            Some(true) => {}
            Some(false) => return Err(Refusal::WrongScope),
            None => return Err(self.no_longer_asked(id).await),
        }
        Ok(EventBody::ApprovalResolved {
            approval_id: id.clone(),
            decision: Some(Box::new(answer.decision())),
            by_setting: false,
        })
    }

    fn deliver_computer_answer(&self, id: &ApprovalId, answer: Answer) {
        if let Some(pending) = self.state.lock().computer_requests.remove(id) {
            let _ = pending.answer.send(answer);
        }
    }

    async fn no_longer_asked(&self, id: &ApprovalId) -> Refusal {
        let (chat, id) = (self.id.clone(), id.clone());
        let Ok(hub) = self.hub() else { return Refusal::Expired };
        match hub.blocking(move |store| store.approval_was_decided(&chat, &id)).await {
            Ok(true) => Refusal::AlreadyAnswered,
            Ok(false) | Err(_) => Refusal::Expired,
        }
    }
}
