//! The log can't say which untaken prompts the last hub handed over, but the worker says what it gave the agent that
//! the agent hasn't taken, so the new hub hands over the rest, once each, in order. Of a worker that says nothing of
//! what it holds, what this hub recorded since it started is dropped.

use std::sync::Arc;

use protocol::event::{EventBody, NoticeLevel};
use protocol::model::{ApprovalId, Seq};
use tokio::sync::oneshot;
use tracing::warn;

use super::super::{AgentRun, Item, LiveSession, Origin};
use super::Outgoing;

impl LiveSession {
    /// `unread` and `approvals` are what the worker says it holds, which a worker that doesn't say leaves `None`.
    pub(crate) async fn take_up_line(
        self: &Arc<Self>,
        through: Seq,
        unread: Option<Vec<Seq>>,
        approvals: Option<Vec<ApprovalId>>,
    ) {
        // After what the worker held back has been taken in, so what the agent took meanwhile isn't sent again.
        let (done, flushed) = oneshot::channel();
        self.send_item(Item::Flush(done)).await;
        let _ = flushed.await;
        match unread {
            Some(held) => self.hand_over_the_rest_of_the_line(&held).await,
            None => self.take_back_what_wasnt_handed_over().await,
        }
        for approval in approvals.into_iter().flatten() {
            self.give_the_recorded_answer(&approval, through).await;
        }
    }

    /// What the hub holds is what it keeps for the turn's end. Those come first, since the line is handed over in
    /// order.
    ///
    /// Under `handing`, so no hand-over is half done as `handed_through` is set. None can start meanwhile either: the
    /// workspace stays disconnected until its worker has been taken up, and a hub that's starting serves no client.
    async fn hand_over_the_rest_of_the_line(&self, held: &[Seq]) {
        let _handing = self.handing.lock().await;
        let rest: Vec<Seq> = {
            let mut state = self.state.lock();
            let mut held = held.to_vec();
            held.extend(&state.after_the_turn);
            let rest: Vec<Seq> =
                state.progress.queue.untaken().iter().copied().filter(|seq| !held.contains(seq)).collect();
            let before = |seq: &&Seq| rest.first().is_none_or(|first| *seq < first);
            state.handed_through = held.iter().filter(before).max().copied();
            rest
        };
        if let Some(last) = rest.last() {
            self.outgoing.push(Outgoing::Deliver { seq: *last, slots: None });
        }
    }

    pub(super) async fn give_allowed(&self, agent: AgentRun, mut first: Seq, through: Seq) {
        let Ok(hub) = self.hub() else { return };
        while first <= through {
            let events = match hub.read_page(self.id.clone(), first, through).await {
                Ok(events) if events.is_empty() => return,
                Ok(events) => events,
                Err(e) => {
                    warn!(name: "session.answer_unread", session_id = %self.id, error = %e, "Couldn't read automatic answers");
                    return;
                }
            };
            for event in events {
                first = event.seq.next();
                let EventBody::ApprovalResolved { approval_id, decision: Some(decision), by_setting: true } =
                    event.body
                else {
                    continue;
                };
                if event.run.is_some() {
                    continue;
                }
                if self.state.lock().agent != Some(agent) {
                    return;
                }
                if let Err(e) = self.pass_on(approval_id, *decision).await {
                    warn!(name: "session.allowed_undelivered", session_id = %self.id, error = %e, "Couldn't pass on a tool's use the hub allowed");
                }
            }
        }
    }

    /// Gives the agent the answer recorded to `approval`, unless it's open, or the delivery task will give it. An
    /// answer to a secret question can't be given again, since the hub never kept it, so the question is asked again,
    /// and the chat says why.
    async fn give_the_recorded_answer(&self, approval: &ApprovalId, through: Seq) {
        if self.state.lock().kept_answers.contains(approval) {
            return;
        }
        let Ok(hub) = self.hub() else { return };
        let (id, asked) = (self.id.clone(), approval.clone());
        let Some(run) = self.state.lock().agent.map(|agent| agent.run) else { return };
        let read = hub.blocking(move |store| store.recorded_answer(&id, &asked, run, through)).await;
        let (asked, decision) = match read {
            Ok(Some(read)) if self.state.lock().agent.is_some_and(|agent| agent.run == run) => read,
            Ok(_) => return,
            Err(e) => {
                warn!(name: "session.answer_unread", session_id = %self.id, error = %e, "Couldn't read an approval's answer back");
                return;
            }
        };
        let EventBody::ApprovalRequested { request, .. } = &asked else { return };
        let had_secrets = request.secret_questions().next().is_some()
            && matches!(decision, protocol::capability::approvals::Decision::Answer { .. });
        if !had_secrets {
            if let Err(e) = self.pass_on(approval.clone(), decision).await {
                warn!(name: "session.answer_unsent", session_id = %self.id, error = %e, "Couldn't give the agent an answer again");
            }
            return;
        }
        let message = "The hub restarted before the agent was given the answer to a question whose answer is secret, which the hub doesn't keep. It's asked again.";
        let notice = EventBody::Notice { level: NoticeLevel::Warning, message: message.into(), subagent: None };
        self.record_or_log(Origin::Hub, notice).await;
        self.record_or_log(Origin::Run { run, current: true, numbered: None, timing: None }, asked).await;
    }
}
