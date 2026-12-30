//! Whether an agent's call to the hub comes from the run the chat is on, and the requests that run is waiting
//! for the person to decide.

use std::collections::HashMap;

use hub_scheduling::Stream;
use protocol::capability::approvals::{Asks, Decision, Remember, Request};
use protocol::client::{ApiError, ErrorCode};
use protocol::computer::{Answer, Asked, ComputerRequest, Refusal};
use protocol::event::About;
use protocol::model::{ApprovalId, CommandId, RunId};
use protocol::worker::REVIEW_WITHIN;
use protocol::worker::executions::TurnId;
use tokio::sync::{oneshot, watch};
use tokio::time::timeout;

use super::SavedSchedule;
use super::dispatch::Dispatch;
use super::handle::SchedulerHandle;
use super::link::Link;
use crate::store::StoreError;
use crate::worker_link::WorkerLinkId;

/// The run that made a call, and the connection the call came on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RunCaller {
    pub(crate) link: WorkerLinkId,
    pub(crate) run: RunId,
    pub(crate) observed: Option<u64>,
}

impl RunCaller {
    pub(crate) fn turn(self) -> Option<TurnId> {
        Some(TurnId { run: self.run, number: self.observed? })
    }
}

#[cfg(test)]
impl RunCaller {
    pub(crate) fn for_chat(hub: &crate::hub::Hub, chat: &protocol::model::ChatId) -> Self {
        let workspace = hub.store().chat_workspace(chat).unwrap();
        let link = hub.running_worker(&workspace).unwrap().id();
        let run = hub.store().saved_schedule(chat).unwrap().run().unwrap().id;
        Self { link, run, observed: hub.store().saved_schedule(chat).unwrap().turn().map(|t| t.number) }
    }

    /// For a tool that doesn't check it again.
    pub(crate) fn made_up() -> Self {
        Self { link: WorkerLinkId::next(), run: RunId::new(1), observed: None }
    }
}

/// Held in memory, since only the call that asked for permission can act on it.
#[derive(Default)]
pub(super) struct Callers {
    pub(super) stops: watch::Sender<()>,
    /// A delayed call from this run must be refused even after the worker reports no agent.
    pub(super) last_exit: Option<RunId>,
    requests: HashMap<ApprovalId, Waiting>,
    /// Calls that came before the chat had caught up with their connection.
    unchecked: Vec<(RunCaller, oneshot::Sender<bool>)>,
}

struct Waiting {
    turn: TurnId,
    /// `None` once it's refused but the hub has yet to record that.
    answer: Option<Reply>,
}

enum Reply {
    Change(oneshot::Sender<bool>),
    Computer(Asked, oneshot::Sender<Answer>),
}

impl SchedulerHandle {
    pub(crate) async fn can_ask(&self, caller: RunCaller) -> bool {
        self.work(move |dispatch, link| {
            if dispatch.is_live(caller, link)? != Some(true) {
                return Ok(false);
            }
            let current = dispatch.chat.read(&dispatch.store)?.run();
            Ok(current.and_then(|run| run.capabilities.as_ref()).is_some_and(|c| c.asking.chat_questions.is_some()))
        })
        .await
        .unwrap_or(false)
    }

    /// Take the Stop subscription in the same step as checking the run, before any command can start.
    pub(crate) async fn computer_command(&self, caller: RunCaller) -> Result<watch::Receiver<()>, Refusal> {
        self.work(move |dispatch, link| {
            let live = dispatch.is_live(caller, link)? == Some(true)
                && caller.turn().is_some()
                && dispatch.turn()? == caller.turn();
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
                let request = ComputerRequest { asked: asked.clone(), hub, prompt_from: None };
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
            heard = timeout(REVIEW_WITHIN, answered) => heard.ok().and_then(Result::ok),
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
            let turn = waiting.turn;
            let closed = match admission {
                Some((until, access)) => dispatch.store.answer_hub_request_until(
                    &mut dispatch.chat,
                    &id,
                    (turn, answer.decision()),
                    until,
                    || access.registered(),
                )?,
                None => {
                    Ok(dispatch.store.close_hub_request(&mut dispatch.chat, &id, Some((turn, answer.decision())))?)
                }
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
    pub(crate) async fn is_live(&self, caller: RunCaller) -> bool {
        let (told, live) = oneshot::channel();
        let asked = self.work(move |dispatch, _| {
            dispatch.callers.unchecked.push((caller, told));
            Ok(())
        });
        asked.await.is_ok() && live.await.unwrap_or(false)
    }

    /// Returns once the person allows the change. Dropping this withdraws the request.
    pub(crate) async fn approve_change(
        &self,
        caller: RunCaller,
        id: ApprovalId,
        request: Request,
    ) -> Result<(), ApiError> {
        let (answer, answered) = oneshot::channel();
        let opened = self
            .work(move |dispatch, link| {
                dispatch.propose(caller, id, About::Itself, request, Reply::Change(answer), link)
            })
            .await;
        if !opened? {
            return Err(conflict("The agent is no longer working in this chat."));
        }
        match timeout(REVIEW_WITHIN, answered).await {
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

    /// The person's answer to one of [`Self::approve_change`]'s requests.
    pub(crate) async fn decide_change(&self, id: ApprovalId, decision: Decision) -> Result<(), ApiError> {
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
        let decided = self.work(move |dispatch, _| dispatch.decide_change(&id, decision, allow)).await;
        if decided? { Ok(()) } else { Err(conflict("This change is no longer waiting.")) }
    }
}

impl Dispatch {
    /// False if it can't be decided any more.
    fn propose(
        &mut self,
        caller: RunCaller,
        id: ApprovalId,
        about: About,
        request: Request,
        answer: Reply,
        link: Option<&Link>,
    ) -> Result<bool, StoreError> {
        let Some(turn) = caller.turn() else { return Ok(false) };
        let open = self.is_live(caller, link)? == Some(true)
            && self.store.open_hub_request(&mut self.chat, turn, &id, about, request)?;
        if open {
            self.callers.requests.insert(id, Waiting { turn, answer: Some(answer) });
        }
        Ok(open)
    }

    /// False if it can't be decided any more.
    fn decide_change(&mut self, id: &ApprovalId, decision: Decision, allow: bool) -> Result<bool, StoreError> {
        let Some(waiting) = self.callers.requests.get(id) else { return Ok(false) };
        let (turn, heard) = (waiting.turn, waiting.heard());
        if !heard || !self.store.close_hub_request(&mut self.chat, id, Some((turn, decision)))? {
            return Ok(false);
        }
        if let Some(Reply::Change(answer)) = self.callers.requests.remove(id).and_then(|waiting| waiting.answer) {
            let _ = answer.send(allow);
        }
        Ok(true)
    }

    /// Answers the calls that waited for the chat to catch up, and cancels each request whose caller has gone,
    /// or whose run is no longer on the turn it asked in. A lost connection alone ends no request. A cancellation that
    /// can't be recorded is tried again.
    pub(super) fn settle_callers(&mut self, link: Option<&Link>) {
        for (caller, told) in std::mem::take(&mut self.callers.unchecked) {
            match self.is_live(caller, link) {
                Ok(Some(live)) => drop(told.send(live)),
                Ok(None) if !told.is_closed() => self.callers.unchecked.push((caller, told)),
                Ok(None) => {}
                Err(_) => drop(told.send(false)),
            }
        }
        for (id, mut waiting) in std::mem::take(&mut self.callers.requests) {
            if self.chat.read(&self.store).is_ok_and(|saved| !saved.undecided.contains(&id)) {
                continue;
            }
            if !waiting.heard() || self.turn().ok().flatten() != Some(waiting.turn) {
                waiting.answer = None;
                if self.store.close_hub_request(&mut self.chat, &id, None).is_ok() {
                    continue;
                }
            }
            self.callers.requests.insert(id, waiting);
        }
    }

    /// `None` until the chat has caught up with the caller's connection and heard of its run. A new agent can call
    /// before the worker's event about it is recorded, since nothing orders the two. Run IDs only go up, so an older
    /// run has been replaced. An exit on this connection settles calls even after the run is gone.
    fn is_live(&mut self, caller: RunCaller, link: Option<&Link>) -> Result<Option<bool>, StoreError> {
        let Some(on) = link.filter(|on| on.id >= caller.link) else { return Ok(None) };
        if on.id != caller.link {
            return Ok(Some(false));
        }
        if self.callers.last_exit.is_some_and(|run| run >= caller.run) {
            return Ok(Some(false));
        }
        let facts = self.facts_on(link)?;
        if caller.turn().is_some_and(|turn| facts.saved.awaiting_turn(turn)) {
            return Ok(None);
        }
        let heard_of = facts.saved.run().is_some_and(|current| current.id >= caller.run);
        Ok((facts.stream == Stream::CaughtUp && heard_of).then(|| runs(facts.saved, caller.run)))
    }

    fn turn(&mut self) -> Result<Option<TurnId>, StoreError> {
        let saved = self.chat.read(&self.store)?;
        Ok(saved.turn().filter(|turn| saved.admits(*turn)))
    }
}

impl Waiting {
    fn heard(&self) -> bool {
        match &self.answer {
            Some(Reply::Change(reply)) => !reply.is_closed(),
            Some(Reply::Computer(_, reply)) => !reply.is_closed(),
            None => false,
        }
    }
}

fn runs(saved: &SavedSchedule, run: RunId) -> bool {
    saved.run().is_some_and(|current| current.id == run)
}

fn conflict(why: &str) -> ApiError {
    ApiError::new(ErrorCode::Conflict, why)
}

fn expired() -> ApiError {
    conflict("The request expired or was cancelled. Nothing was changed.")
}
