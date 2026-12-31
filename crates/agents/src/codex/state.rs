use std::collections::HashMap;

use protocol::capability::approvals::{ApprovalMode, Request};
use protocol::capability::calls::Call;
use protocol::model::{ApprovalId, MessageId, Seq, SubagentId, ToolUseId};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::time::Instant;

use super::notices::TurnError;
use crate::registry::Launch;

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, Eq, Hash)]
#[serde(transparent)]
pub(super) struct ThreadId(pub(super) String);

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, Eq, Hash)]
#[serde(transparent)]
pub(super) struct TurnId(pub(super) String);

pub(super) struct Waiting {
    pub(super) request: Request,
    pub(super) native: NativeRequest,
    /// The subagent that asks, or `None` for the agent itself.
    pub(super) parent: Option<SubagentId>,
}

#[derive(Default)]
pub(super) struct Work {
    pub(super) pending_error: Option<TurnError>,
    pub(super) writing: Vec<(MessageId, super::streaming::Kind)>,
    /// Cancelling the turn stops these, including any already on the background list.
    pub(super) terminals: HashMap<ToolUseId, Terminal>,
    pub(super) calls: HashMap<ToolUseId, Call>,
    pub(super) searches: HashMap<ToolUseId, String>,
    /// Commands shown in the chat, including those left by earlier turns.
    pub(super) background: HashMap<ToolUseId, BackgroundCommand>,
}

/// Codex's terminal session ID, distinct from the shell's OS PID.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct ProcessId(pub(super) String);

pub(super) struct Terminal {
    /// For a command that needed approval, Codex gives its process ID only in the terminal list.
    pub(super) process: Option<ProcessId>,
    started: Instant,
}

impl Terminal {
    pub(super) fn started(process: Option<ProcessId>) -> Self {
        Self { process, started: Instant::now() }
    }
}

pub(super) struct BackgroundCommand {
    pub(super) command: String,
    pub(super) started: Instant,
}

impl Work {
    /// Codex gives even a quick command a terminal. Another item starting on the same thread shows the overlap.
    pub(super) fn show_running(&mut self, starting: Option<&str>) -> bool {
        let before = self.background.len();
        for (id, terminal) in &self.terminals {
            if Some(id.as_str()) != starting
                && !self.background.contains_key(id)
                && let Some(Call::Command(command)) = self.calls.get(id)
            {
                let running = BackgroundCommand { command: command.command.clone(), started: terminal.started };
                self.background.insert(id.clone(), running);
            }
        }
        self.background.len() != before
    }

    pub(super) fn leave_running(&mut self) -> bool {
        let changed = self.show_running(None);
        for (id, _) in self.terminals.drain() {
            self.calls.remove(&id);
        }
        changed
    }

    pub(super) fn drop_calls(&mut self) -> (Vec<ToolUseId>, bool) {
        self.searches.clear();
        let before = self.background.len();
        for (id, _) in self.terminals.drain() {
            self.background.remove(&id);
        }
        (self.calls.drain().map(|(id, _)| id).collect(), self.background.len() != before)
    }
}

pub(super) enum NativeRequest {
    Command { id: Value, call: ToolUseId },
    File(Value),
    Server(Value),
    Questions { id: Value, keys: Vec<String> },
    Plan,
}

impl NativeRequest {
    pub(super) fn id(&self) -> Option<&Value> {
        match self {
            Self::Command { id, .. } | Self::File(id) | Self::Server(id) | Self::Questions { id, .. } => Some(id),
            Self::Plan => None,
        }
    }
}

pub(super) struct Ended {
    pub(super) outcome: protocol::event::TurnOutcome,
    pub(super) error: Option<TurnError>,
    pub(super) raw: String,
}

pub(super) struct AskedCompaction {
    pub(super) asked: Seq,
    pub(super) turn: Option<TurnId>,
    pub(super) answered: bool,
}

pub(super) struct Conversation {
    pub(super) thread: Option<ThreadId>,
    pub(super) goal: Option<protocol::capability::turns::Goal>,
    /// Whether the goal has been active since the last Cancel began, even if it isn't now.
    pub(super) goal_was_active: bool,
    pub(super) pending_completion: Option<protocol::capability::turns::GoalMet>,
    pub(super) blocked_turn: Option<TurnId>,
    pub(super) reply_id: Option<MessageId>,
    pub(super) turn: Option<TurnId>,
    /// Set under the same lock that clears `turn`, so a turn that ended before `turn/start`'s caller got the answer
    /// isn't taken back as the active one.
    pub(super) last_ended: Option<TurnId>,
    pub(super) held_end: Option<Ended>,
    /// Input stays closed from native completion through a plan decision or the main result.
    pub(super) finishing: bool,
    /// The turn that refused a steer. It takes none for the rest of its life.
    pub(super) refuses_steers: Option<TurnId>,
    /// The prompt given through `hand_off` that Codex hasn't settled.
    pub(super) handoff: Option<super::handoff::InFlight>,
    pub(super) retries: u32,
    pub(super) settings: Launch,
    pub(super) usage: super::usage::Usage,
    /// Settings accepted while working belong to the next turn, not the one finishing.
    pub(super) turn_mode: Option<ApprovalMode>,
    /// The compaction asked for, from when it's sent until the turn Codex compacts in ends.
    pub(super) compaction: Option<AskedCompaction>,
    pub(super) waiting: HashMap<ApprovalId, Waiting>,
    pub(super) work: HashMap<Option<SubagentId>, Work>,
    pub(super) subagents: super::subagents::Subagents,
    pub(super) plan: Option<String>,
    pub(super) reply: Option<String>,
    pub(super) cancelling: bool,
}

impl Conversation {
    pub(super) fn new(settings: Launch) -> Self {
        Self {
            thread: None,
            goal: None,
            goal_was_active: false,
            pending_completion: None,
            blocked_turn: None,
            reply_id: None,
            turn: None,
            last_ended: None,
            held_end: None,
            finishing: false,
            refuses_steers: None,
            handoff: None,
            retries: 0,
            settings,
            usage: super::usage::Usage::default(),
            turn_mode: None,
            compaction: None,
            waiting: HashMap::new(),
            work: HashMap::new(),
            subagents: super::subagents::Subagents::default(),
            plan: None,
            reply: None,
            cancelling: false,
        }
    }

    pub(super) fn started(&mut self, id: TurnId) -> Option<Seq> {
        self.turn = Some(id.clone());
        self.finishing = false;
        self.reply = None;
        self.reply_id = None;
        self.blocked_turn = None;
        self.retries = 0;
        self.plan = None;
        let Some(asked) = self.compaction.as_mut().filter(|asked| asked.turn.is_none()) else {
            self.usage.model.get_or_insert_with(|| self.settings.model.clone());
            return None;
        };
        // Codex chooses the model for a compaction we ask for and can omit a reroute.
        self.usage.model = None;
        asked.turn = Some(id);
        Some(asked.asked)
    }

    /// A subagent's request is on its own thread, so it holds up nothing on the agent's thread.
    pub(super) fn asking(&self) -> bool {
        self.waiting.values().any(|waiting| waiting.parent.is_none())
    }

    pub(super) fn work(&mut self, parent: Option<&SubagentId>) -> &mut Work {
        self.work.entry(parent.cloned()).or_default()
    }

    pub(super) fn writing_final_answer(&self) -> bool {
        self.work
            .get(&None)
            .is_some_and(|work| work.writing.iter().any(|(_, kind)| *kind == super::streaming::Kind::FinalAnswer))
    }

    pub(super) fn is_current_turn(&self, parent: Option<&SubagentId>, params: &Value) -> bool {
        let turn = match parent {
            None => self.turn.as_ref(),
            Some(id) => self.subagents.runs.get(id).filter(|run| !run.ended).and_then(|run| run.turn.as_ref()),
        };
        turn.is_some_and(|id| Some(id.0.as_str()) == params["turnId"].as_str())
    }

    pub(super) fn take_plan(&mut self) -> Option<String> {
        let mode = self.turn_mode.take();
        self.plan.take().filter(|text| mode.is_some_and(|m| m.plan) && !text.trim().is_empty())
    }
}

#[cfg(test)]
mod tests {
    use protocol::model::AgentKind;

    use super::Conversation;
    use crate::codex::claims::{full_access, plan};
    #[test]
    fn next_turn_settings_do_not_turn_a_reply_into_a_plan_or_release_a_plan() {
        let mut state =
            Conversation::new(crate::registry::on(AgentKind::Codex, super::super::one_off::ONE_OFF_MODEL).unwrap());
        state.turn_mode = Some(full_access());
        state.settings.mode = plan();
        state.reply = Some("Done".into());
        assert!(state.take_plan().is_none());
        assert_eq!(state.reply.as_deref(), Some("Done"));
        state.turn_mode = Some(plan());
        state.settings.mode = full_access();
        state.plan = Some("Do this".into());
        assert_eq!(state.take_plan().as_deref(), Some("Do this"));
    }
}
