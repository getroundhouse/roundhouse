//! The log can't say which untaken prompts the last hub handed over, but the worker says what it gave the agent that
//! the agent hasn't taken, so the new hub hands over the rest, once each, in order. Of a worker that says nothing of
//! what it holds, what this hub recorded since it started is dropped.

use std::sync::Arc;

use protocol::event::{EventBody, NoticeLevel};
use protocol::model::{ApprovalId, Seq};
use tokio::sync::oneshot;
use tracing::warn;

use super::super::{Item, LiveSession, Origin};
use super::Outgoing;

impl LiveSession {
    /// `unread` and `approvals` are what the worker says it holds, which a worker that doesn't say leaves `None`.
    pub(crate) async fn take_up_line(self: &Arc<Self>, unread: Option<Vec<Seq>>, approvals: Option<Vec<ApprovalId>>) {
        // After what the worker held back has been taken in, so what the agent took meanwhile isn't sent again.
        let (done, flushed) = oneshot::channel();
        self.send_item(Item::Flush(done)).await;
        let _ = flushed.await;
        match unread {
            Some(held) => self.hand_over_the_rest_of_the_line(&held).await,
            None => self.take_back_what_wasnt_handed_over().await,
        }
        for approval in approvals.into_iter().flatten() {
            self.give_the_recorded_answer(&approval).await;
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
            held.extend(state.after_the_turn.iter().map(|prompt| prompt.seq));
            let rest: Vec<Seq> =
                state.progress.queue.untaken().iter().copied().filter(|seq| !held.contains(seq)).collect();
            let before = |seq: &&Seq| rest.first().is_none_or(|first| *seq < first);
            state.handed_through = held.iter().filter(before).max().copied();
            rest
        };
        if let Some(last) = rest.last() {
            self.hand_over(Outgoing::Deliver { seq: *last });
        }
    }

    /// Gives the agent the answer recorded to `approval`, unless it's open, or the delivery task will give it. An
    /// answer to a secret question can't be given again, since the hub never kept it, so the question is asked again,
    /// and the chat says why.
    async fn give_the_recorded_answer(&self, approval: &ApprovalId) {
        if self.state.lock().kept_answers.contains(approval) {
            return;
        }
        let Ok(hub) = self.hub() else { return };
        let (id, asked) = (self.id.clone(), approval.clone());
        let read = hub
            .blocking(move |store| Ok((store.approval_decision(&id, &asked)?, store.approval_asked(&id, &asked)?)))
            .await;
        let (decision, asked) = match read {
            Ok(read) => read,
            Err(e) => {
                warn!(name: "session.answer_unread", session_id = %self.id, error = %e, "Couldn't read an approval's answer back");
                return;
            }
        };
        // Open, or never answered, or cancelled, which an agent that's cancelled doesn't wait on.
        let (Some(Some(decision)), Some(asked)) = (decision, asked) else { return };
        let EventBody::ApprovalRequested { request, .. } = &asked else { return };
        let had_secrets = request.secret_questions().next().is_some()
            && matches!(decision, protocol::capability::approvals::Decision::Answer { .. });
        if !had_secrets {
            if let Err(e) = self.pass_on(approval.clone(), decision).await {
                warn!(name: "session.answer_unsent", session_id = %self.id, error = %e, "Couldn't give the agent an answer again");
            }
            return;
        }
        let Some(run) = self.state.lock().agent.map(|agent| agent.run) else { return };
        let message = "The hub restarted before the agent was given the answer to a question whose answer is secret, which the hub doesn't keep. It's asked again.";
        let notice = EventBody::Notice { level: NoticeLevel::Warning, message: message.into(), subagent: None };
        self.record_or_log(Origin::Hub, notice).await;
        self.record_or_log(Origin::Run { run, current: true, numbered: None, timing: None }, asked).await;
    }
}
