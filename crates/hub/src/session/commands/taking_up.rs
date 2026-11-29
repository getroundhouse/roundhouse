//! Taking up what a worker says it holds of an agent's line, as the hub that restarted finds it.
//!
//! The log has each prompt, and request to compact, the agent hasn't taken, and can't say which of them the hub handed
//! over and which it never did, since that was only in the last hub's memory. The worker can: it says what it gave the
//! agent that the agent hasn't taken, as each hub connects. So the line the new hub hands over is the log's untaken
//! ones the worker doesn't hold, which the agent gets once, in the order they were recorded. A worker that says
//! nothing of what it holds is one from before it did, and the most that can be told of its agent's line is what this
//! hub recorded since it started, which was never handed over, so that's dropped, as a prompt for a worker the hub
//! can't reach is.
//!
//! What the worker keeps, in memory, is what the agent holds. What the hub keeps is the log, with the store's queue, and
//! what it rebuilds from the log and the worker's report, so nothing of the line survives only in a hub's memory but a
//! stop asked while the worker couldn't be reached, which the spec says a restart loses.

use std::sync::Arc;

use protocol::event::{EventBody, NoticeLevel};
use protocol::model::{ApprovalId, Seq};
use tokio::sync::oneshot;
use tracing::warn;

use super::super::{Item, LiveSession, Origin};
use super::Outgoing;

impl LiveSession {
    /// Once the hub has taken up the agent's worker, and what the worker sent while it was held is recorded: hands the
    /// rest of the line over, and gives the agent the answers the log has for what it waits on. `unread` and
    /// `approvals` are what the worker says it holds, which a worker that doesn't say leaves `None`.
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

    /// Hands over the untaken ones neither the worker nor the hub holds, which the agent was never given, in order. What
    /// the worker holds is what it says, and what the hub holds is what it keeps for the turn's end, which the worker
    /// gave back as the run refused it. Those come before the rest, since the line is handed over in order, so the agent
    /// was given everything up to the first it wasn't.
    ///
    /// Under `handing`, so no hand-over is half done as `handed_through` is set. None can start meanwhile either: after
    /// a connection dropped the workspace stays disconnected until its worker has been taken up, which the delivery task
    /// waits for, and a hub that's starting serves no client, so nothing is sent to a chat, until it has carried on.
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

    /// Gives the agent the answer the log has to the approval it's waiting on, unless it's open, or the delivery task
    /// will give it. An answer with what was typed to a secret question can't be given again, since the hub never kept
    /// it, so the question is asked again, as the agent's own request, and the chat says why.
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
        self.record_or_log(Origin::Run { run, current: true, numbered: None }, asked).await;
    }
}
