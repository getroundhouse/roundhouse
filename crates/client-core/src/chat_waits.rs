//! Why a chat's prompts and its Stop haven't gone yet, worded for the person. The hub decides all of it.

use protocol::client::chat_controls::{ChatControlState, ChatStatus, Hold, Suspension, Waiting};
use protocol::client::queue::Queue;
use protocol::client::window::{PromptState, SentPrompt};
use protocol::model::Seq;

/// These waits usually pass in a moment. Time each reason separately before showing it.
pub fn timed_wait(view: &ChatControlState) -> Option<Waiting> {
    view.delivery.waiting.filter(|why| matches!(why, Waiting::Connection | Waiting::Preparing))
}

/// What each prompt still on its way waits for, by its place in the transcript. One that should go in a moment has
/// nothing to say. `agent` is what the person calls the chat's agent. See [`timed_wait`] for `lasting`.
pub fn of_prompts(view: &ChatControlState, sent: &[SentPrompt], agent: &str, lasting: bool) -> Vec<(Seq, String)> {
    let Some((first, rest)) = sent.split_first() else { return Vec::new() };
    let what = match first.state {
        PromptState::Uncertain => Some(format!("confirmation from {agent}")),
        PromptState::Sending => None,
        PromptState::Pending => waited_for(view, agent, lasting),
    };
    let Some(what) = what else { return Vec::new() };
    let behind = rest.iter().map(|prompt| (prompt.logged, "Waiting for the prompt before it".to_string()));
    std::iter::once((first.logged, format!("Waiting for {what}"))).chain(behind).collect()
}

/// Why the queue doesn't move by itself. `None` while it only waits its turn.
pub fn of_queue(view: &ChatControlState, queue: &Queue, agent: &str, lasting: bool) -> Option<String> {
    if queue.chat != view.id || queue.rows.is_empty() {
        return None;
    }
    let why = if matches!(view.activity.status, ChatStatus::Stopping(_)) {
        "waiting for the agent to stop".to_string()
    } else if matches!(view.activity.status, ChatStatus::Stopped) {
        "waiting since the agent stopped".to_string()
    } else if let Some(failure) = &view.delivery.suspended {
        let since = match failure {
            Suspension::Turn => "the turn failed",
            Suspension::Launch => "the agent couldn’t start",
            Suspension::Exit => "the agent exited",
            Suspension::Interrupted => "the turn was interrupted",
            Suspension::Unknown => "something went wrong",
        };
        format!("waiting since {since}")
    } else if view.delivery.has_pending || view.delivery.waiting == Some(Waiting::TurnEnd) {
        return None;
    } else {
        format!("waiting for {}", waited_for(view, agent, lasting)?)
    };
    Some(format!("Queued, {why}"))
}

/// When the composer offers Stop, including while a prompt is on its way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StopOffer {
    #[default]
    Hidden,
    Available,
    Pending,
    Retry,
}

impl StopOffer {
    pub fn of(view: &ChatControlState) -> Self {
        match &view.activity.status {
            ChatStatus::Stopping(false) => Self::Pending,
            ChatStatus::Stopping(true) => Self::Retry,
            ChatStatus::Preparing | ChatStatus::Starting | ChatStatus::Working | ChatStatus::WaitingApproval => {
                Self::Available
            }
            ChatStatus::Idle | ChatStatus::Stopped | ChatStatus::Failed => Self::Hidden,
        }
    }

    /// Until the agent stops, the hub refuses an immediate send even if Stop needs another press.
    pub fn blocks_send(self) -> bool {
        matches!(self, Self::Pending | Self::Retry)
    }
}

/// Explain a Stop only if it needs a connection or failed.
pub fn of_stop(view: &ChatControlState) -> Option<String> {
    let ChatStatus::Stopping(failed) = &view.activity.status else { return None };
    match failed {
        true => Some("The agent may still be working. Press Stop to try again.".into()),
        false if view.delivery.waiting == Some(Waiting::Connection) => {
            Some("Waiting to reconnect. The agent may still be working.".into())
        }
        false => None,
    }
}

/// Follows "Waiting for". `None` for what usually passes in a moment, and for a reason this build can't name.
fn waited_for(view: &ChatControlState, agent: &str, lasting: bool) -> Option<String> {
    if !lasting && timed_wait(view).is_some() {
        return None;
    }
    let what = match view.delivery.waiting? {
        Waiting::Held(hold) => match hold {
            Hold::ChatClosed => "the chat to be reopened",
            Hold::WorkspaceUnavailable => "the workspace to be available",
            Hold::EndingForArchive => "the workspace to be archived",
            Hold::SetupRunning => "setup to finish",
            Hold::Unknown => return None,
        },
        Waiting::Goal => "the goal to be met or cleared",
        Waiting::GoalTurns => "the agent to stop working on its goal",
        Waiting::Files => "its files to reach the agent’s machine",
        Waiting::Connection => "the agent’s machine to be reached",
        Waiting::AgentEnding => return Some(format!("{agent} to stop")),
        Waiting::Preparing => return Some(format!("what {agent} needs to start")),
        Waiting::AnotherAgent => "the agent before it to finish",
        Waiting::Login => "an account the new agent can use",
        Waiting::AgentUnfit => "a mode the new agent has",
        Waiting::Approval => "your answer to the agent",
        Waiting::TurnEnd => "this turn to finish",
        Waiting::Handoff
        | Waiting::Replay
        | Waiting::AgentStarting
        | Waiting::Input
        | Waiting::StopOutcome
        | Waiting::StopAgain
        | Waiting::Unknown => return None,
    };
    Some(what.to_string())
}

#[cfg(test)]
mod tests {

    use super::*;

    fn view(status: ChatStatus, waiting: Option<Waiting>) -> ChatControlState {
        let mut chat = protocol::fixtures::open_chat("s");
        chat.activity.status = status;
        chat.delivery.waiting = waiting;
        chat
    }

    fn sent(at: u64, state: PromptState) -> SentPrompt {
        SentPrompt { id: format!("m{at}").as_str().into(), logged: Seq::new(at), state }
    }

    #[test]
    fn the_first_prompt_says_what_it_waits_for_and_those_after_wait_for_it() {
        let two = |state| [sent(3, state), sent(5, PromptState::Pending)];
        let said =
            |waiting, state| of_prompts(&view(ChatStatus::Preparing, Some(waiting)), &two(state), "Codex", false);
        let both = |first: &str| {
            vec![(Seq::new(3), first.to_string()), (Seq::new(5), "Waiting for the prompt before it".to_string())]
        };

        let setup = Waiting::Held(Hold::SetupRunning);
        assert_eq!(said(setup, PromptState::Pending), both("Waiting for setup to finish"));
        let unsure = both("Waiting for confirmation from Codex");
        assert_eq!(said(Waiting::Handoff, PromptState::Uncertain), unsure);
        assert_eq!(said(Waiting::Connection, PromptState::Uncertain), unsure, "whatever else is in the way");
        for passing in [PromptState::Sending, PromptState::Pending] {
            assert!(said(Waiting::Handoff, passing).is_empty(), "{passing:?} should be over in a moment");
        }
    }

    #[test]
    fn connecting_and_preparing_are_named_only_once_the_wait_lasts() {
        let prompts = [sent(3, PromptState::Pending)];
        for (reason, note) in [
            (Waiting::Connection, "Waiting for the agent’s machine to be reached"),
            (Waiting::Preparing, "Waiting for what Codex needs to start"),
        ] {
            let chat = view(ChatStatus::Preparing, Some(reason));
            assert!(of_prompts(&chat, &prompts, "Codex", false).is_empty(), "{reason:?}");
            assert_eq!(of_prompts(&chat, &prompts, "Codex", true)[0].1, note);
        }
    }

    #[test]
    fn the_queue_says_why_it_holds_but_not_that_it_waits_its_turn() {
        let next = protocol::model::QueuedPrompt {
            client_msg_id: "q".into(),
            revision: 0,
            prompt: protocol::prompt::Prompt::new("next"),
            from: protocol::prompt::PromptFrom::Person,
            compaction: None,
        };
        let mut queue = Queue { chat: "s".into(), rows: vec![(&next).into()], next: None };
        let said = |status, waiting| of_queue(&view(status, waiting), &queue, "Codex", false);

        assert_eq!(said(ChatStatus::Working, Some(Waiting::TurnEnd)), None);
        for failed in [false, true] {
            assert_eq!(said(ChatStatus::Stopping(failed), None).unwrap(), "Queued, waiting for the agent to stop");
        }
        assert_eq!(said(ChatStatus::Stopped, None).unwrap(), "Queued, waiting since the agent stopped");
        assert_eq!(
            said(ChatStatus::Idle, Some(Waiting::Goal)).unwrap(),
            "Queued, waiting for the goal to be met or cleared"
        );
        let mut failed = view(ChatStatus::Working, Some(Waiting::TurnEnd));
        failed.delivery.suspended = Some(Suspension::Exit);
        assert_eq!(of_queue(&failed, &queue, "Codex", false).unwrap(), "Queued, waiting since the agent exited");
        let mut behind = view(ChatStatus::Preparing, Some(Waiting::Connection));
        assert_eq!(of_queue(&behind, &queue, "Codex", false), None);
        assert_eq!(
            of_queue(&behind, &queue, "Codex", true).unwrap(),
            "Queued, waiting for the agent’s machine to be reached"
        );
        behind.delivery.has_pending = true;
        assert_eq!(of_queue(&behind, &queue, "Codex", true), None);
        queue.rows.clear();
        assert_eq!(of_queue(&view(ChatStatus::Stopped, None), &queue, "Codex", false), None, "nothing's queued");
    }

    #[test]
    fn the_composer_offers_stop_and_retry_from_the_chat_controls() {
        let offer = |status| StopOffer::of(&view(status, None));
        assert_eq!(offer(ChatStatus::Idle), StopOffer::Hidden);
        assert!(!offer(ChatStatus::Working).blocks_send());
        let pending = offer(ChatStatus::Stopping(false));
        assert_eq!(pending, StopOffer::Pending);
        assert!(pending.blocks_send());
        let retry = offer(ChatStatus::Stopping(true));
        assert_eq!(retry, StopOffer::Retry);
        assert!(retry.blocks_send());
        assert!(!offer(ChatStatus::Stopped).blocks_send());
    }

    #[test]
    fn only_a_stop_that_failed_or_needs_a_connection_has_a_hint() {
        let said = |failed, waiting| of_stop(&view(ChatStatus::Stopping(failed), waiting));

        assert_eq!(
            said(true, Some(Waiting::StopAgain)).as_deref(),
            Some("The agent may still be working. Press Stop to try again.")
        );
        assert_eq!(
            said(false, Some(Waiting::Connection)).as_deref(),
            Some("Waiting to reconnect. The agent may still be working.")
        );
        assert_eq!(said(false, Some(Waiting::Replay)), None);
        assert_eq!(said(false, Some(Waiting::StopOutcome)), None);
        assert_eq!(said(false, None), None);
        assert_eq!(of_stop(&view(ChatStatus::Working, None)), None);
    }
}
