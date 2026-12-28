//! Why a chat's prompts and its Stop haven't gone yet, worded for the person. The hub decides all of it.

use protocol::client::chat_view::{ChatStatus, ChatView, Failure, Hold, PromptState, PromptView, Waiting};
use protocol::model::{QueuedPrompt, Seq, Session};

/// Whether the hub is still getting ready what the agent starts with. It's usually over in a moment, so it's worded
/// only once it's `lasting`, which whoever shows it times.
pub fn may_pass(view: &ChatView) -> bool {
    view.waiting == Some(Waiting::Preparing)
}

/// What each prompt still on its way waits for, by its place in the transcript. One that should go in a moment has
/// nothing to say. `agent` is what the person calls the chat's agent. See [`may_pass`] for `lasting`.
pub fn of_prompts(view: &ChatView, agent: &str, lasting: bool) -> Vec<(Seq, String)> {
    let mut sent = view.prompts.iter().filter_map(|prompt| match prompt {
        PromptView::Sent { logged, state, .. } => Some((*logged, *state)),
        PromptView::Queued(_) => None,
    });
    let Some((first, state)) = sent.next() else { return Vec::new() };
    let what = match state {
        PromptState::Uncertain => Some(format!("confirmation from {agent}")),
        PromptState::Sending => None,
        PromptState::Pending => waited_for(view, agent, lasting),
    };
    let Some(what) = what else { return Vec::new() };
    let behind = sent.map(|(logged, _)| (logged, "Waiting for the prompt before it".to_string()));
    std::iter::once((first, format!("Waiting for {what}"))).chain(behind).collect()
}

/// The prompts the person can still change, in order.
pub fn queued(view: &ChatView) -> impl Iterator<Item = &QueuedPrompt> {
    view.prompts.iter().filter_map(|prompt| match prompt {
        PromptView::Queued(prompt) => Some(prompt),
        PromptView::Sent { .. } => None,
    })
}

/// Why the queue doesn't move by itself. `None` while it only waits its turn.
pub fn of_queue(view: &ChatView, agent: &str, lasting: bool) -> Option<String> {
    queued(view).next()?;
    let why = if matches!(view.status, ChatStatus::Stopping(_)) {
        "waiting for the agent to stop".to_string()
    } else if matches!(view.status, ChatStatus::Stopped) {
        "waiting since the agent stopped".to_string()
    } else if let Some(failure) = &view.suspended {
        let since = match failure {
            Failure::Turn { .. } => "the turn failed",
            Failure::Launch { .. } => "the agent couldn’t start",
            Failure::Exit { .. } => "the agent exited",
            Failure::Interrupted => "the turn was interrupted",
            Failure::Unknown => "something went wrong",
        };
        format!("waiting since {since}")
    } else if view.prompts.iter().any(|prompt| matches!(prompt, PromptView::Sent { .. }))
        || view.waiting == Some(Waiting::TurnEnd)
    {
        return None;
    } else {
        format!("waiting for {}", waited_for(view, agent, lasting)?)
    };
    Some(format!("Queued, {why}"))
}

/// The composer offers Stop only during a turn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StopOffer {
    #[default]
    Hidden,
    Available,
    Pending,
    Retry,
}

impl StopOffer {
    /// Until the first `view` arrives, the record says enough to draw the right buttons.
    pub fn of(chat: &Session, view: Option<&ChatView>) -> Self {
        match view.map(|v| &v.status) {
            Some(ChatStatus::Stopping(None)) => Self::Pending,
            Some(ChatStatus::Stopping(Some(_))) => Self::Retry,
            status if status.map_or_else(|| chat.status.in_turn(), ChatStatus::in_turn) => Self::Available,
            _ => Self::Hidden,
        }
    }

    /// Until the agent stops, the hub refuses an immediate send even if Stop needs another press.
    pub fn blocks_send(self) -> bool {
        matches!(self, Self::Pending | Self::Retry)
    }
}

/// Explain a Stop only if it needs a connection or failed.
pub fn of_stop(view: &ChatView) -> Option<String> {
    let ChatStatus::Stopping(failed) = &view.status else { return None };
    match failed {
        Some(_) => Some("The agent may still be working. Press Stop to try again.".into()),
        None if view.waiting == Some(Waiting::Connection) => {
            Some("Waiting to reconnect. The agent may still be working.".into())
        }
        None => None,
    }
}

/// Follows "Waiting for". `None` for what usually passes in a moment, and for a reason this build can't name.
fn waited_for(view: &ChatView, agent: &str, lasting: bool) -> Option<String> {
    let what = match view.waiting? {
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
        Waiting::Preparing if lasting => return Some(format!("what {agent} needs to start")),
        Waiting::AnotherAgent => "the agent before it to finish",
        Waiting::Login => "an account the new agent can use",
        Waiting::AgentUnfit => "a mode the new agent has",
        Waiting::Approval => "your answer to the agent",
        Waiting::TurnEnd => "this turn to finish",
        Waiting::Preparing
        | Waiting::Handoff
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
    use protocol::model::{AgentKind, AskingToCompact, SessionStatus};
    use protocol::prompt::{Prompt, PromptFrom};

    use super::*;

    fn view(status: ChatStatus, waiting: Option<Waiting>, prompts: Vec<PromptView>) -> ChatView {
        ChatView {
            status,
            stale: false,
            prompts,
            unconfirmed: Vec::new(),
            waiting,
            suspended: None,
            tasks: Vec::new(),
            agent: AgentKind::Codex,
            steering: None,
            switch_refused: None,
            compacting: AskingToCompact::NothingToCompact,
        }
    }

    fn sent(at: u64, state: PromptState) -> PromptView {
        PromptView::Sent { id: format!("m{at}").as_str().into(), logged: Seq::new(at), state }
    }

    fn next() -> PromptView {
        PromptView::Queued(QueuedPrompt {
            intent: None,
            client_msg_id: "q".into(),
            prompt: Prompt::new("next"),
            from: PromptFrom::Person,
            compaction: None,
        })
    }

    #[test]
    fn the_first_prompt_says_what_it_waits_for_and_those_after_wait_for_it() {
        let two = |state| vec![sent(3, state), next(), sent(5, PromptState::Pending)];
        let said = |waiting, state| of_prompts(&view(ChatStatus::Preparing, Some(waiting), two(state)), "Codex", false);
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
    fn what_the_agent_starts_with_is_named_only_once_it_takes_long() {
        let chat = view(ChatStatus::Preparing, Some(Waiting::Preparing), vec![sent(3, PromptState::Pending)]);
        assert!(may_pass(&chat) && of_prompts(&chat, "Codex", false).is_empty());
        assert_eq!(of_prompts(&chat, "Codex", true)[0].1, "Waiting for what Codex needs to start");
    }

    #[test]
    fn the_queue_says_why_it_holds_but_not_that_it_waits_its_turn() {
        let said = |status, waiting| of_queue(&view(status, waiting, vec![next()]), "Codex", false);

        assert_eq!(said(ChatStatus::Working, Some(Waiting::TurnEnd)), None);
        for cause in [None, Some("still running".into())] {
            assert_eq!(said(ChatStatus::Stopping(cause), None).unwrap(), "Queued, waiting for the agent to stop");
        }
        assert_eq!(said(ChatStatus::Stopped, None).unwrap(), "Queued, waiting since the agent stopped");
        assert_eq!(
            said(ChatStatus::Idle, Some(Waiting::Goal)).unwrap(),
            "Queued, waiting for the goal to be met or cleared"
        );
        let mut failed = view(ChatStatus::Working, Some(Waiting::TurnEnd), vec![next()]);
        failed.suspended = Some(Failure::Exit { code: None, signal: None });
        assert_eq!(of_queue(&failed, "Codex", false).unwrap(), "Queued, waiting since the agent exited");
        let behind = vec![next(), sent(4, PromptState::Pending)];
        assert_eq!(of_queue(&view(ChatStatus::Preparing, Some(Waiting::Connection), behind), "Codex", false), None);
        assert_eq!(of_queue(&view(ChatStatus::Stopped, None, Vec::new()), "Codex", false), None, "nothing's queued");
    }

    #[test]
    fn the_composer_uses_the_record_only_until_the_chat_view_arrives() {
        let chat = Session { status: SessionStatus::Running, ..protocol::fixtures::session("s") };
        let offer = |status| StopOffer::of(&chat, Some(&view(status, None, Vec::new())));
        assert_eq!(StopOffer::of(&chat, None), StopOffer::Available);
        assert_eq!(offer(ChatStatus::Idle), StopOffer::Hidden);
        assert!(!offer(ChatStatus::Working).blocks_send());
        let pending = offer(ChatStatus::Stopping(None));
        assert_eq!(pending, StopOffer::Pending);
        assert!(pending.blocks_send());
        let retry = offer(ChatStatus::Stopping(Some("still running".into())));
        assert_eq!(retry, StopOffer::Retry);
        assert!(retry.blocks_send());
        assert!(!offer(ChatStatus::Stopped).blocks_send());
    }

    #[test]
    fn only_a_stop_that_failed_or_needs_a_connection_has_a_hint() {
        let said = |failed: Option<&str>, waiting| {
            of_stop(&view(ChatStatus::Stopping(failed.map(str::to_string)), waiting, Vec::new()))
        };

        assert_eq!(
            said(Some("couldn't confirm exit within 5 s"), Some(Waiting::StopAgain)).as_deref(),
            Some("The agent may still be working. Press Stop to try again.")
        );
        assert_eq!(
            said(None, Some(Waiting::Connection)).as_deref(),
            Some("Waiting to reconnect. The agent may still be working.")
        );
        assert_eq!(said(None, Some(Waiting::Replay)), None);
        assert_eq!(said(None, Some(Waiting::StopOutcome)), None);
        assert_eq!(said(None, None), None);
        assert_eq!(of_stop(&view(ChatStatus::Working, None, Vec::new())), None);
    }
}
