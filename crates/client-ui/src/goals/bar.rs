use std::cell::Cell;
use std::rc::Rc;

use client_core::goals::{exhausted, objective};
use client_core::records::Snapshot;
use protocol::capability::turns::{Goal, GoalStatus};
use protocol::client::chat_controls::{ChatControlState, GoalChange};

#[derive(Default)]
pub struct Bar {
    pub(crate) goal: Option<Goal>,
    pub(crate) offered: bool,
    pub(crate) unsupported: Option<client_core::Round>,
    pub(crate) open: bool,
    pub(crate) held: Rc<Cell<bool>>,
    pub(crate) pending: Option<GoalChange>,
    pub(crate) failed: Option<GoalChange>,
}

#[derive(Clone, Copy)]
pub enum Action {
    Toggle,
    Pause,
    Resume,
    Clear,
}

pub enum Effect {
    Nothing,
    Empty,
    Ask(GoalChange),
    Error(&'static str),
}

impl Bar {
    pub fn sync(&mut self, records: &Snapshot, chat: &ChatControlState, round: client_core::Round) -> bool {
        let reconnected = self.unsupported.is_some_and(|last| last != round);
        if reconnected {
            self.unsupported = None;
        }
        let offered = records.offers_goals(chat);
        let goal = records.goal(&chat.id).filter(|g| g.status != GoalStatus::Met);
        if !reconnected && self.goal.as_ref() == goal && self.offered == offered {
            return false;
        }
        self.offered = offered;
        let changed = match (&self.goal, goal) {
            (Some(old), Some(new)) => !old.same_target(new),
            (None, None) => false,
            _ => true,
        };
        if changed {
            self.failed = None;
            self.held.set(false);
            self.open = goal.is_some_and(|g| !matches!(g.status, GoalStatus::Active | GoalStatus::Blocked));
        }
        self.goal = goal.cloned();
        true
    }

    pub fn typed(&mut self) {
        if self.goal.is_none() {
            self.failed = None;
        }
    }

    /// Returns nothing for an ordinary prompt, including an agent's own slash commands.
    pub fn submit(&mut self, text: &str, files: bool) -> Option<Effect> {
        if self.unsupported.is_some() && objective(text).is_some() {
            return Some(Effect::Error("This connection doesn’t support goals."));
        }
        if !self.offered {
            return None;
        }
        let objective = objective(text)?;
        if self.pending.is_some() {
            return Some(Effect::Nothing);
        }
        if files {
            return Some(Effect::Error("Send files in a separate prompt before setting a goal."));
        }
        if self.goal.is_some() {
            self.open = true;
            return Some(if objective.is_empty() {
                Effect::Empty
            } else {
                Effect::Error("Clear the current goal before setting another.")
            });
        }
        if objective.is_empty() {
            return Some(Effect::Nothing);
        }
        Some(self.ask(GoalChange::Start { objective: objective.into(), budget_tokens: None }))
    }

    pub fn act(&mut self, action: Action) -> Effect {
        if self.pending.is_some() || !self.offered || self.unsupported.is_some() {
            return Effect::Nothing;
        }
        match action {
            Action::Toggle => self.open = !self.open,
            Action::Pause => {
                if let Some(goal) = &self.goal {
                    return self.ask(GoalChange::Pause { target: goal.target() });
                }
            }
            Action::Resume => {
                if let Some(goal) = &self.goal {
                    return self.ask(GoalChange::Resume { target: goal.target() });
                }
            }
            Action::Clear => {
                if let Some(goal) = &self.goal {
                    return self.ask(GoalChange::Clear { target: goal.target() });
                }
            }
        }
        Effect::Nothing
    }

    fn ask(&mut self, change: GoalChange) -> Effect {
        self.failed = None;
        self.pending = Some(change.clone());
        Effect::Ask(change)
    }

    /// Only a successful start consumes the draft that was submitted.
    pub fn answered(&mut self, result: &Result<(), client_core::ClientError>, round: client_core::Round) -> bool {
        let Some(change) = self.pending.take() else { return false };
        if let Err(error) = result {
            if error.is_unsupported() {
                self.unsupported = Some(round);
                return false;
            }
            if matches!(change, GoalChange::Pause { .. }) {
                self.open = true;
            }
            self.failed = Some(change);
            return false;
        }
        matches!(change, GoalChange::Start { .. })
    }

    pub(crate) fn status(&self) -> Option<GoalStatus> {
        let goal = self.goal.as_ref()?;
        // Codex keeps saying budgetLimited even after the person raises the total. It still needs Resume.
        Some(if goal.status == GoalStatus::OverBudget && !exhausted(goal) { GoalStatus::Paused } else { goal.status })
    }
}
