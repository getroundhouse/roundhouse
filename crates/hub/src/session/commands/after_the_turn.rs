//! A prompt the run refused while its turn ran, as Codex refuses one it can't steer, is sent once the turn ends, and so
//! is any recorded after it. Each stays untaken meanwhile, and a turn that's stopped, fails or whose agent goes drops
//! them.

use protocol::attachment::AttachmentFile;
use protocol::capability::prompts::Extras;
use protocol::capability::{Capabilities, Control};
use protocol::client::{ApiError, ErrorCode};
use protocol::event::EventBody;
use protocol::model::Seq;
use protocol::prompt::Prompt;
use tracing::warn;

use super::super::{Command, LiveSession, LiveState, Origin};
use super::requests::Sent;

#[derive(Debug)]
pub(in super::super) struct Sendable {
    pub(super) seq: Seq,
    pub(super) prompt: Prompt<AttachmentFile>,
    pub(super) extras: Extras,
}

impl Sendable {
    /// A run that doesn't claim hidden context gets the prompt without it, rather than refusing the prompt.
    fn control(&self, claims: &Capabilities) -> Control {
        let mut extras = self.extras.clone();
        if claims.prompts.hidden_context.is_none() {
            extras.context = None;
        }
        Control::Prompt { seq: self.seq, prompt: self.prompt.clone(), extras }
    }
}

impl LiveState {
    fn in_turn(&self) -> bool {
        self.progress.status.in_turn()
    }

    /// Whether the agent is on a turn, or has been handed a prompt it hasn't taken. One kept for the turn's end it
    /// hasn't been given doesn't count, nor one still waiting its turn to be handed over.
    pub(in super::super) fn on_a_turn(&self) -> bool {
        let kept = |seq: &Seq| self.after_the_turn.iter().any(|prompt| prompt.seq == *seq);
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

/// What becomes of a prompt the run refused, as the session's live state is when the hub takes the refusal in.
enum Refused {
    /// Kept for the turn's end, since the turn runs.
    Kept,
    /// Dropped, as it would have been at the turn's end, since the turn has ended and dropped what waited for it.
    Dropped(Seq),
    /// To send again, since the turn has ended and sends what waited for it.
    Again(Box<Sendable>),
}

impl LiveSession {
    /// Sends it, or keeps it for the turn's end, behind any kept already, or if the run refuses it as one it takes only
    /// then.
    pub(super) async fn send_prompt(&self, prompt: Sendable) -> Result<(), ApiError> {
        match self.keep_behind_any(prompt) {
            Some(prompt) => self.send_or_keep(prompt).await,
            None => Ok(()),
        }
    }

    /// A refusal the hub takes in only once the turn has ended goes as the turn's end would have taken it, so what
    /// becomes of it follows what the person did, not which of the two the hub heard of first.
    async fn send_or_keep(&self, mut prompt: Sendable) -> Result<(), ApiError> {
        // Twice, since the turn may have ended between the run refusing it and the hub taking that in.
        for _ in 0..2 {
            match self.send_to_agent(|claims| prompt.control(claims)).await? {
                Sent::Took => return Ok(()),
                Sent::AfterTheTurn => match self.refused(prompt) {
                    Refused::Kept => return Ok(()),
                    Refused::Dropped(seq) => {
                        self.record_or_log(Origin::Hub, EventBody::PromptDropped { prompt: seq }).await;
                        return Ok(());
                    }
                    Refused::Again(again) => prompt = *again,
                },
            }
        }
        Err(ApiError::new(ErrorCode::Worker, "the agent won't take the prompt, though its turn has ended"))
    }

    /// Keeps `prompt` for the turn's end if any is kept already, and otherwise hands it back. It's under the lock the
    /// turn's end is taken in under, so what was kept can't be sent unseen between the two.
    fn keep_behind_any(&self, prompt: Sendable) -> Option<Sendable> {
        let mut state = self.state.lock();
        if !state.keeps_any() {
            return Some(prompt);
        }
        state.after_the_turn.push(prompt);
        None
    }

    /// Decides what becomes of a prompt the run refused, under the lock the turn's end is taken in under, so the turn
    /// can't end unseen between the two.
    fn refused(&self, prompt: Sendable) -> Refused {
        let mut state = self.state.lock();
        if state.in_turn() {
            state.after_the_turn.push(prompt);
            Refused::Kept
        } else if state.drops_what_waited() {
            Refused::Dropped(prompt.seq)
        } else {
            Refused::Again(Box::new(prompt))
        }
    }

    /// Records each prompt kept for the turn's end as dropped, as the turn's end does once the chat has closed. Its
    /// run refused them, so it says nothing of them, and the chat's next prompt would otherwise be kept behind them.
    pub(super) async fn take_back_what_waited_for_the_turns_end(&self) {
        let kept: Vec<Seq> = {
            let mut state = self.state.lock();
            let kept = std::mem::take(&mut state.after_the_turn);
            let untaken = state.progress.queue.untaken();
            kept.into_iter().map(|prompt| prompt.seq).filter(|seq| untaken.contains(seq)).collect()
        };
        for prompt in kept {
            self.record_or_log(Origin::Hub, EventBody::PromptDropped { prompt }).await;
        }
    }

    pub(in super::super) fn wake_after_the_turn(&self) {
        if let Err(e) = self.commands.try_send(Command::SendAfterTheTurn) {
            warn!(
                name: "session.waiting_unasked",
                session_id = %self.id,
                error = %e,
                "Couldn't ask for what waited for the turn's end to be sent"
            );
        }
    }

    /// The turn may look to have started again by now, from a prompt recorded since, which is kept to follow these, so
    /// that isn't asked. Once the run refuses one again, the rest follow it.
    pub(super) async fn after_the_turn(&self) {
        let Ok(hub) = self.hub() else { return };
        let Ok(_prompt) = hub.prompt_guard().await else { return };
        let (kept, dropping) = {
            let mut state = self.state.lock();
            let kept = std::mem::take(&mut state.after_the_turn);
            // Any dropped since, as when the agent went away, which drops every prompt it hadn't taken.
            let untaken = state.progress.queue.untaken();
            let kept: Vec<Sendable> = kept.into_iter().filter(|prompt| untaken.contains(&prompt.seq)).collect();
            (kept, state.drops_what_waited())
        };
        if dropping {
            for prompt in kept {
                self.record_or_log(Origin::Hub, EventBody::PromptDropped { prompt: prompt.seq }).await;
            }
            return;
        }
        let mut kept = kept.into_iter();
        while let Some(prompt) = kept.next() {
            let seq = prompt.seq;
            match self.send_or_keep(prompt).await {
                // Its worker says whether the agent has it, as `Handed::LeftForItsWorker` says. The rest aren't kept
                // on, since no turn's end would send them: they stay in the line, and follow it as it's taken up.
                Err(_) if self.left_for_its_worker(&hub) => return,
                Err(e) => self.not_delivered(seq, e).await,
                Ok(()) if self.state.lock().keeps_any() => {
                    self.state.lock().after_the_turn.extend(kept);
                    return;
                }
                Ok(()) => {}
            }
        }
    }
}
