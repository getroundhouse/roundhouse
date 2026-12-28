//! Whether an agent's call to the hub comes from the run the chat is on, and the requests that run is waiting
//! for the person to decide.

use std::collections::HashMap;

use hub_scheduling::Stream;
use protocol::capability::approvals::{Asks, Decision, Remember, Request};
use protocol::client::{ApiError, ErrorCode};
use protocol::computer::{Answer, Asked, ComputerRequest, Refusal};
use protocol::event::About;
use protocol::model::{ApprovalId, ClientDevice, CommandId, RunId};
use protocol::worker::PROJECT_REVIEW;
use protocol::worker::sessions::{Execution, Foreground};
use tokio::sync::{oneshot, watch};
use tokio::time::timeout;

use super::dispatch::Dispatch;
use super::handle::SessionHandle;
use super::link::Link;
use super::{SavedSession, SessionControl};
use crate::store::StoreError;
use crate::worker_link::WorkerLinkId;

/// The run that made a call, and the connection the call came on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RunCaller {
    pub(crate) link: WorkerLinkId,
    pub(crate) run: RunId,
}

#[cfg(test)]
impl RunCaller {
    pub(crate) fn for_chat(hub: &crate::hub::Hub, chat: &protocol::model::SessionId) -> Self {
        let workspace = hub.store().get_session(chat).unwrap().session.workspace_id;
        let link = hub.running_worker(&workspace).unwrap().id();
        let run = hub.store().saved_session(chat).unwrap().run().unwrap().id;
        Self { link, run }
    }

    /// For a tool that doesn't check it again.
    pub(crate) fn made_up() -> Self {
        Self { link: WorkerLinkId::next(), run: RunId::new(1) }
    }
}

/// Discovery and sign-in can run while an agent is starting. A tool call can beat the first prompt's
/// acknowledgement to the hub, even though the agent is already acting on it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Calling {
    Agent,
    Tool,
}

/// Held in memory, since only the call that asked for permission can act on it.
#[derive(Default)]
pub(super) struct Callers {
    pub(super) stops: watch::Sender<()>,
    requests: HashMap<ApprovalId, Waiting>,
    /// Calls that came before the chat had caught up with their connection.
    unchecked: Vec<(RunCaller, Calling, oneshot::Sender<bool>)>,
}

struct Waiting {
    run: RunId,
    /// `None` once it's refused but the hub has yet to record that.
    answer: Option<Reply>,
}

enum Reply {
    Project(oneshot::Sender<bool>),
    Computer(Asked, oneshot::Sender<Answer>),
}

impl SessionHandle {
    pub(crate) async fn prompted_from(&self) -> Option<ClientDevice> {
        self.work(|dispatch, _| Ok(dispatch.chat.prompted_from().cloned())).await.ok().flatten()
    }

    /// Take the Stop subscription in the same step as checking the run, before any command can start.
    pub(crate) async fn computer_command(&self, caller: RunCaller) -> Result<watch::Receiver<()>, Refusal> {
        self.work(move |dispatch, link| {
            let live = dispatch.is_live(caller, link)? == Some(true) && !dispatch.stopping()?;
            Ok(live.then(|| dispatch.callers.stops.subscribe()))
        })
        .await
        .ok()
        .flatten()
        .ok_or(Refusal::ChatUnavailable)
    }

    pub(crate) async fn ask_about_computer(
        &self,
        caller: RunCaller,
        id: ApprovalId,
        command: CommandId,
        (asked, hub, why): (Asked, String, String),
        gone: impl Future<Output = ()>,
    ) -> Result<Answer, Refusal> {
        let (answer, answered) = oneshot::channel();
        let opened = self
            .work(move |dispatch, link| {
                let prompt_from = dispatch.chat.prompted_from().cloned();
                let request = ComputerRequest { asked: asked.clone(), hub, prompt_from };
                let request =
                    Request { asks: Asks::Computer { request }, suggested: Vec::new(), always: true, why: Some(why) };
                dispatch.propose(caller, id, About::Command(command), request, Reply::Computer(asked, answer), link)
            })
            .await;
        if !matches!(opened, Ok(true)) {
            return Err(Refusal::Expired);
        }
        let heard = tokio::select! {
            biased;
            heard = timeout(PROJECT_REVIEW, answered) => heard.ok().and_then(Result::ok),
            () = gone => None,
        };
        if heard.is_none() {
            let _ = self.reconsider().await;
        }
        heard.ok_or(Refusal::Expired)
    }

    pub(crate) async fn decide_computer(
        &self,
        id: ApprovalId,
        answer: Answer,
        edit: Option<&crate::hub::Edit<'_>>,
    ) -> rrpc::Result<Result<(), Refusal>> {
        let admission = edit.map(crate::hub::Edit::admission);
        self.work(move |dispatch, _| {
            let waiting = dispatch.callers.requests.get(&id);
            let Some(waiting) = waiting.filter(|waiting| waiting.heard()) else {
                let decided = dispatch.store.approval_was_decided(&dispatch.chat.id, &id)?;
                return Ok(Ok(Err(if decided { Refusal::AlreadyAnswered } else { Refusal::Expired })));
            };
            let Some(Reply::Computer(asked, _)) = &waiting.answer else {
                return Ok(Ok(Err(Refusal::WrongScope)));
            };
            if !answer.fits(asked) {
                return Ok(Ok(Err(Refusal::WrongScope)));
            }
            if !dispatch.in_turn(waiting.run)? {
                return Ok(Ok(Err(Refusal::Expired)));
            }
            let closed = match admission {
                Some((until, access)) => dispatch.store.answer_hub_request_until(
                    &mut dispatch.chat,
                    &id,
                    answer.decision(),
                    until,
                    || access.registered(),
                )?,
                None => Ok(dispatch.store.close_hub_request(&mut dispatch.chat, &id, Some(answer.decision()))?),
            };
            match closed {
                Err(error) => return Ok(Err(error)),
                Ok(false) => return Ok(Ok(Err(Refusal::Expired))),
                Ok(true) => {}
            }
            if let Some(Reply::Computer(_, reply)) = dispatch.callers.requests.remove(&id).and_then(|w| w.answer) {
                let _ = reply.send(answer);
            }
            Ok(Ok(Ok(())))
        })
        .await
        .map_err(|_| rrpc::Error::Internal)?
    }

    /// Whether the chat is on this run, as its worker says on this connection. Waits for the chat to catch up with the
    /// connection, however long that takes.
    pub(crate) async fn is_live(&self, caller: RunCaller, calling: Calling) -> bool {
        let (told, live) = oneshot::channel();
        let asked = self.work(move |dispatch, _| {
            dispatch.callers.unchecked.push((caller, calling, told));
            Ok(())
        });
        asked.await.is_ok() && live.await.unwrap_or(false)
    }

    /// Returns once the person allows the change. Dropping this withdraws the request.
    pub(crate) async fn approve_project(
        &self,
        caller: RunCaller,
        id: ApprovalId,
        request: Request,
    ) -> Result<(), ApiError> {
        let (answer, answered) = oneshot::channel();
        let opened = self
            .work(move |dispatch, link| {
                dispatch.propose(caller, id, About::Itself, request, Reply::Project(answer), link)
            })
            .await;
        if !opened? {
            return Err(conflict("The agent is no longer working in this chat."));
        }
        match timeout(PROJECT_REVIEW, answered).await {
            Ok(Ok(true)) => Ok(()),
            Ok(Ok(false)) => Err(conflict("The person declined the change. Do not retry it.")),
            Ok(Err(_)) => Err(expired()),
            Err(_) => {
                // The receiver has gone, so the chat cancels the request as it decides again.
                let _ = self.reconsider().await;
                Err(expired())
            }
        }
    }

    /// The person's answer to one of [`Self::approve_project`]'s requests.
    pub(crate) async fn decide_project(&self, id: ApprovalId, decision: Decision) -> Result<(), ApiError> {
        let allow = match decision {
            Decision::Allow { remember: Remember::Once } => true,
            Decision::Deny { keep: None, .. } => false,
            Decision::Allow { .. }
            | Decision::Deny { .. }
            | Decision::Answer { .. }
            | Decision::ApprovePlan { .. }
            | Decision::KeepPlanning { .. }
            | Decision::Grant { .. }
            | Decision::Respond(_)
            | Decision::Unknown => return Err(ApiError::new(ErrorCode::InvalidRequest, "Decide this change once.")),
        };
        let decided = self.work(move |dispatch, _| dispatch.decide_project(&id, decision, allow)).await;
        if decided? { Ok(()) } else { Err(conflict("This project change is no longer waiting.")) }
    }
}

impl Dispatch {
    fn propose(
        &mut self,
        caller: RunCaller,
        id: ApprovalId,
        about: About,
        request: Request,
        answer: Reply,
        link: Option<&Link>,
    ) -> Result<bool, StoreError> {
        let open = self.is_live(caller, link)? == Some(true)
            && self.in_turn(caller.run)?
            && self.store.open_hub_request(&mut self.chat, &id, about, request)?;
        if open {
            self.callers.requests.insert(id, Waiting { run: caller.run, answer: Some(answer) });
        }
        Ok(open)
    }

    /// False if it can't be decided any more.
    fn decide_project(&mut self, id: &ApprovalId, decision: Decision, allow: bool) -> Result<bool, StoreError> {
        let Some(waiting) = self.callers.requests.get(id) else { return Ok(false) };
        let (run, heard) = (waiting.run, waiting.heard());
        if !heard || !self.in_turn(run)? || !self.store.close_hub_request(&mut self.chat, id, Some(decision))? {
            return Ok(false);
        }
        if let Some(Reply::Project(answer)) = self.callers.requests.remove(id).and_then(|waiting| waiting.answer) {
            let _ = answer.send(allow);
        }
        Ok(true)
    }

    /// Answers the calls that waited for the chat to catch up, and cancels each request whose caller has gone,
    /// or whose run is no longer on the turn it asked in. A lost connection alone ends no request. A cancellation that
    /// can't be recorded is tried again.
    pub(super) fn settle_callers(&mut self, link: Option<&Link>) {
        for (caller, calling, told) in std::mem::take(&mut self.callers.unchecked) {
            match self.ready(caller, calling, link) {
                Ok(Some(live)) => drop(told.send(live)),
                Ok(None) if !told.is_closed() => self.callers.unchecked.push((caller, calling, told)),
                Ok(None) => {}
                Err(_) => drop(told.send(false)),
            }
        }
        for (id, mut waiting) in std::mem::take(&mut self.callers.requests) {
            if !waiting.heard() || !self.in_turn(waiting.run).unwrap_or(false) {
                waiting.answer = None;
                if self.store.close_hub_request(&mut self.chat, &id, None).is_ok() {
                    continue;
                }
            }
            self.callers.requests.insert(id, waiting);
        }
    }

    fn ready(&mut self, caller: RunCaller, calling: Calling, link: Option<&Link>) -> Result<Option<bool>, StoreError> {
        let live = self.is_live(caller, link)?;
        if live == Some(true) && calling == Calling::Tool {
            let saved = self.chat.read(&self.store)?;
            if saved.handoff.is_some()
                && saved.control == SessionControl::Active
                && saved
                    .execution
                    .as_ref()
                    .is_some_and(|e| matches!(e.foreground, Foreground::Starting | Foreground::Idle))
            {
                return Ok(None);
            }
        }
        Ok(live)
    }

    /// `None` until the chat has caught up with the caller's connection and heard of its run. A new agent can call
    /// before the worker's event about it is recorded, since nothing orders the two. Run IDs only go up, so an older
    /// run has been replaced. With no run recorded, this can't tell a new agent from one that has exited.
    fn is_live(&mut self, caller: RunCaller, link: Option<&Link>) -> Result<Option<bool>, StoreError> {
        let Some(on) = link.filter(|on| on.id >= caller.link) else { return Ok(None) };
        if on.id != caller.link {
            return Ok(Some(false));
        }
        let facts = self.facts_on(link)?;
        let recorded = facts.saved.execution.as_ref().and_then(|work| work.run.as_ref());
        let heard_of = recorded.is_some_and(|current| current.id >= caller.run);
        Ok((facts.stream == Stream::CaughtUp && heard_of).then(|| runs(facts.saved, caller.run)))
    }

    fn in_turn(&mut self, run: RunId) -> Result<bool, StoreError> {
        let saved = self.chat.read(&self.store)?;
        let working = saved.execution.as_ref().is_some_and(Execution::in_turn);
        Ok(working && runs(saved, run) && !self.stopping()?)
    }

    fn stopping(&mut self) -> Result<bool, StoreError> {
        Ok(matches!(self.chat.read(&self.store)?.control, SessionControl::Stopping { .. } | SessionControl::Stopped))
    }
}

impl Waiting {
    fn heard(&self) -> bool {
        match &self.answer {
            Some(Reply::Project(reply)) => !reply.is_closed(),
            Some(Reply::Computer(_, reply)) => !reply.is_closed(),
            None => false,
        }
    }
}

fn runs(saved: &SavedSession, run: RunId) -> bool {
    saved.run().is_some_and(|current| current.id == run)
}

fn conflict(why: &str) -> ApiError {
    ApiError::new(ErrorCode::Conflict, why)
}

fn expired() -> ApiError {
    conflict("The request expired or was cancelled. The script was not saved.")
}
