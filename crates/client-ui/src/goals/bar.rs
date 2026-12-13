use client_core::goals::{budget, exhausted, objective};
use client_core::records::Snapshot;
use gpui_kit::component::input::InputState;
use gpui_kit::{App, AppContext as _, Entity, Focusable as _, Window};
use protocol::capability::turns::{Goal, GoalStatus};
use protocol::client::agent::GoalChange;
use protocol::model::Session;

#[derive(Default)]
pub struct Bar {
    pub(crate) goal: Option<Goal>,
    pub(crate) offered: bool,
    pub(crate) unsupported: Option<client_core::Round>,
    pub(crate) open: bool,
    pub(crate) draft_budget: Option<u64>,
    pub(crate) editing: Option<Entity<InputState>>,
    pub(crate) pending: Option<GoalChange>,
    pub(crate) failed: Option<GoalChange>,
}

#[derive(Clone, Copy)]
pub enum Action {
    Toggle,
    Pause,
    Resume,
    Edit,
    Apply,
    Cancel,
    Clear,
}

pub enum Effect {
    Nothing,
    Empty,
    KeepDraft,
    Ask(GoalChange),
    Error(&'static str),
}

impl Bar {
    pub fn sync(&mut self, records: &Snapshot, session: &Session, round: client_core::Round) -> bool {
        let reconnected = self.unsupported.is_some_and(|last| last != round);
        if reconnected {
            self.unsupported = None;
        }
        let offered = records.offers_goals(session);
        let goal = records.goal(session);
        if !reconnected && self.goal.as_ref() == goal && self.offered == offered {
            return false;
        }
        self.offered = offered;
        let changed = self.goal.as_ref().map(|g| (&g.objective, g.created_at, g.status))
            != goal.map(|g| (&g.objective, g.created_at, g.status));
        if changed {
            self.editing = None;
            self.failed = None;
            self.open = goal.is_some_and(|g| g.status != GoalStatus::Active);
        }
        self.goal = goal.cloned();
        true
    }

    pub fn restore_budget(&mut self, amount: Option<u64>) {
        self.draft_budget = amount;
    }

    pub fn budget_to_keep(&self, text: &str) -> Option<u64> {
        objective(text).and(self.draft_budget)
    }

    pub fn typed(&mut self, text: &str) {
        if self.goal.is_none() {
            self.failed = None;
            if objective(text).is_none() {
                self.draft_budget = None;
                self.editing = None;
            }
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
        if self.editing.is_some() {
            return Some(Effect::Error("Apply or cancel the token budget first."));
        }
        Some(self.ask(GoalChange::Start { objective: objective.into(), budget_tokens: self.draft_budget }))
    }

    pub fn act(&mut self, action: Action, window: &mut Window, cx: &mut App) -> Effect {
        if self.pending.is_some() || !self.offered || self.unsupported.is_some() {
            return Effect::Nothing;
        }
        match action {
            Action::Toggle => self.open = !self.open,
            Action::Edit => {
                let amount = self.goal.as_ref().map_or(self.draft_budget, |g| g.budget_tokens);
                let text = amount.map_or_else(String::new, |a| a.to_string());
                let input = cx.new(|cx| InputState::new(window, cx).default_value(text));
                input.focus_handle(cx).focus(window, cx);
                self.editing = Some(input);
            }
            Action::Cancel => self.editing = None,
            Action::Apply => {
                let Some(input) = &self.editing else { return Effect::Nothing };
                let amount = match budget(&input.read(cx).value(), self.goal.as_ref()) {
                    Ok(amount) => amount,
                    Err(e) => return Effect::Error(e),
                };
                if let Some(goal) = &self.goal {
                    return self.ask(GoalChange::Budget { target: goal.target(), budget_tokens: amount });
                }
                self.draft_budget = amount;
                self.editing = None;
                return Effect::KeepDraft;
            }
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
                self.editing = None;
                return false;
            }
            if matches!(change, GoalChange::Pause { .. }) {
                self.open = true;
            }
            self.failed = Some(change);
            return false;
        }
        self.editing = None;
        if matches!(change, GoalChange::Start { .. }) {
            self.draft_budget = None;
            return true;
        }
        false
    }

    pub(crate) fn status(&self) -> Option<GoalStatus> {
        let goal = self.goal.as_ref()?;
        // Codex keeps saying budgetLimited even after the person raises the total. It still needs Resume.
        Some(if goal.status == GoalStatus::OverBudget && !exhausted(goal) { GoalStatus::Paused } else { goal.status })
    }
}
