//! A prompt the run refused while its turn ran, as Codex refuses one it can't steer, is sent once the turn ends, and so
//! is any recorded after it. Each stays untaken meanwhile, and a turn that's stopped, fails or whose agent goes drops
//! them.

use protocol::capability::{Capabilities, Control};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::Seq;

use super::super::{LiveSession, LiveState};
use super::delivery::Handed;
use super::requests::Sent;

impl LiveState {
    fn in_turn(&self) -> bool {
        self.progress.status.in_turn()
    }

    /// Whether the agent is on a turn, or has been handed a prompt it hasn't taken. One kept for the turn's end it
    /// hasn't been given doesn't count, nor one still waiting its turn to be handed over.
    pub(in super::super) fn on_a_turn(&self) -> bool {
        let kept = |seq: &Seq| self.after_the_turn.contains(seq);
        let handed = |seq: &Seq| self.handed_through.is_some_and(|through| *seq <= through);
        self.progress.agent_started_turn() || self.progress.queue.untaken().iter().any(|seq| handed(seq) && !kept(seq))
    }

    pub(in super::super) fn stands(&self) -> Stands {
        Stands { on_a_turn: self.on_a_turn(), in_the_background: !self.progress.background_tasks.is_empty() }
    }

    /// Oldest first, which go with it if it's lost. The ones past them are still waiting in the line, for the next
    /// agent.
    pub(in super::super) fn handed_untaken(&self) -> Vec<Seq> {
        let through = self.handed_through;
        self.progress.queue.untaken().iter().copied().filter(|seq| through.is_some_and(|t| *seq <= t)).collect()
    }

    /// Whether it keeps a prompt for the turn's end, which one recorded after it has to follow.
    fn keeps_any(&self) -> bool {
        !self.after_the_turn.is_empty()
    }

    /// The turn was stopped or failed, so the queue waits for the person, or the chat has closed.
    fn drops_what_waited(&self) -> bool {
        self.progress.queue.is_held() || self.closed_since_asked()
    }
}

/// Whether the agent is on a turn, and whether anything of its runs in the background.
#[derive(Clone, Copy)]
pub(in super::super) struct Stands {
    pub(in super::super) on_a_turn: bool,
    pub(in super::super) in_the_background: bool,
}

impl Stands {
    pub(in super::super) fn is_idle(self) -> bool {
        !self.on_a_turn && !self.in_the_background
    }

    /// Whether it has come off a turn since it `stood`, or come to have nothing in the background either.
    pub(in super::super) fn between_turns_since(self, stood: Stands) -> bool {
        (stood.on_a_turn && !self.on_a_turn) || (!stood.is_idle() && self.is_idle())
    }
}

impl LiveSession {
    pub(super) async fn send_prompt(
        &self,
        seq: Seq,
        control: impl Fn(&Capabilities) -> Control,
    ) -> Result<(), ApiError> {
        // The turn may end between the run refusing the prompt and the hub hearing the refusal.
        for _ in 0..2 {
            if matches!(self.send_to_agent(&control).await?, Sent::Took) {
                return Ok(());
            }
            {
                let mut state = self.state.lock();
                if state.in_turn() {
                    state.after_the_turn.push(seq);
                    return Ok(());
                }
                if !state.drops_what_waited() {
                    continue;
                }
            }
            self.drop_if_untaken(seq).await;
            return Ok(());
        }
        Err(ApiError::new(ErrorCode::Worker, "the agent won't take the prompt, though its turn has ended"))
    }

    pub(super) fn keep_behind_any(&self, seq: Seq) -> bool {
        let mut state = self.state.lock();
        if !state.keeps_any() {
            return false;
        }
        state.after_the_turn.push(seq);
        true
    }

    /// Records each prompt kept for the turn's end as dropped, as the turn's end does once the chat has closed. Its
    /// run refused them, so it says nothing of them, and the chat's next prompt would otherwise be kept behind them.
    pub(super) async fn take_back_what_waited_for_the_turns_end(&self) {
        let kept = std::mem::take(&mut self.state.lock().after_the_turn);
        for seq in kept {
            self.drop_if_untaken(seq).await;
        }
    }

    pub(in super::super) fn wake_after_the_turn(&self) {
        self.outgoing.wake(crate::session::commands::Wake::AfterTheTurn);
    }

    /// The turn may look to have started again by now, from a prompt recorded since, which is kept to follow these, so
    /// that isn't asked. Once the run refuses one again, the rest follow it.
    pub(super) async fn after_the_turn(&self) {
        let Ok(hub) = self.hub() else { return };
        let Ok(_prompt) = hub.prompt_guard().await else { return };
        let stopped = self.stops.subscribe();
        let mut kept = std::mem::take(&mut self.state.lock().after_the_turn).into_iter();
        while let Some(seq) = kept.next() {
            let _handing = self.handing.lock().await;
            if !self.state.lock().progress.queue.untaken().contains(&seq) {
                continue;
            }
            if self.state.lock().drops_what_waited()
                || stopped.has_changed().unwrap_or(true)
                || self.cancelling.try_lock().is_err()
            {
                self.drop_if_untaken(seq).await;
                continue;
            }
            if self.deliver(&hub, seq).await == Handed::LeftForItsWorker {
                return;
            }
            let mut state = self.state.lock();
            if state.keeps_any() {
                state.after_the_turn.extend(kept);
                return;
            }
        }
    }
}
