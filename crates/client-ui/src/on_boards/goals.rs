use gpui_kit::{IntoElement, div};
use look::on_boards::Undecided;
use protocol::capability::turns::{Goal, GoalStatus};
use protocol::client::chat_controls::GoalChange;

use crate::goals::{self, Bar, Blocked, Usage};

pub const OBJECTIVE: &str = "Show PR status at both sidebar widths without covering the branch name.";

#[derive(Clone, Copy)]
pub enum GoalView {
    Writing,
    Starting,
    StartFailed,
    Active,
    Details,
    NoBudget,
    Paused,
    Limited,
    OverBudget,
    Checking,
    PauseFailed,
}

pub fn goal_heading(view: GoalView) -> Undecided {
    Undecided::new(move |window, cx| {
        let mut bar = Bar { offered: true, ..Bar::default() };
        let start = GoalChange::Start { objective: OBJECTIVE.into(), budget_tokens: None };
        match view {
            GoalView::Writing => {}
            GoalView::Starting => bar.pending = Some(start),
            GoalView::StartFailed => bar.failed = Some(start),
            GoalView::Active
            | GoalView::Details
            | GoalView::NoBudget
            | GoalView::Paused
            | GoalView::Limited
            | GoalView::OverBudget
            | GoalView::Checking
            | GoalView::PauseFailed => {
                bar.goal = Some(example(view));
                bar.open = !matches!(view, GoalView::Active | GoalView::Checking);
                if matches!(view, GoalView::PauseFailed) {
                    bar.failed = Some(GoalChange::Pause { target: example(view).target() });
                }
            }
        }
        bar.heading("/goal", !matches!(view, GoalView::Checking), |_, _, _| {}, window, cx)
            .unwrap_or_else(|| div().into_any_element())
    })
}

fn example(view: GoalView) -> Goal {
    let status = match view {
        GoalView::Paused => GoalStatus::Paused,
        GoalView::Limited => GoalStatus::Limited,
        GoalView::OverBudget => GoalStatus::OverBudget,
        GoalView::Checking
        | GoalView::Active
        | GoalView::Writing
        | GoalView::Starting
        | GoalView::StartFailed
        | GoalView::Details
        | GoalView::NoBudget
        | GoalView::PauseFailed => GoalStatus::Active,
    };
    let (used_tokens, seconds) = if status == GoalStatus::OverBudget { (20_125, 1112) } else { (8_420, 372) };
    Goal {
        created_at: Some(17),
        objective: OBJECTIVE.into(),
        status,
        budget_tokens: (!matches!(view, GoalView::NoBudget)).then_some(20_000),
        used_tokens,
        used_seconds: Some(seconds),
        turns: None,
        reply: None,
        blocked_at: None,
    }
}

const CHECK: &str = "Verify PR status at both sidebar widths.";

#[derive(Clone, Copy)]
pub enum GoalCard {
    Blocked,
    BlockedAgain,
    Met,
}

pub(super) fn blocked(objective: &'static str) -> Blocked {
    Blocked::new(objective, Usage { tokens: 14_280, budget: None, seconds: Some(695) }, false)
}

pub fn goal_card(state: GoalCard) -> Undecided {
    Undecided::new(move |window, cx| {
        let card = match state {
            GoalCard::Blocked => blocked(CHECK).draw(|_, _, _| {}, |_| {}, window, cx),
            GoalCard::BlockedAgain => blocked(OBJECTIVE).draw(|_, _, _| {}, |_| {}, window, cx),
            GoalCard::Met => goals::met(CHECK, Usage { tokens: 18_720, budget: None, seconds: Some(849) }, window, cx),
        };
        card.into_any_element()
    })
}

#[derive(Clone, Copy)]
pub enum GoalPlace {
    Unlinked,
    Expanded,
    Away(crate::CardLocation),
}

pub fn blocked_controls(place: GoalPlace) -> Undecided {
    Undecided::new(move |window, cx| {
        let goal = Blocked::new(OBJECTIVE, Usage { tokens: 8420, budget: None, seconds: Some(372) }, false);
        let card = match place {
            GoalPlace::Away(location) => goal.away(location, |_, _, _| {}, window, cx).in_card(),
            GoalPlace::Unlinked | GoalPlace::Expanded => {
                goal.here(matches!(place, GoalPlace::Expanded), |_, _, _| {}, window, cx)
            }
        };
        card.into_any_element()
    })
}
