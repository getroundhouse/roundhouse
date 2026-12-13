use gpui_kit::component::input::InputState;
use gpui_kit::{AppContext as _, IntoElement as _, div};
use look::on_boards::Undecided;
use protocol::capability::turns::{Goal, GoalStatus};
use protocol::client::agent::GoalChange;

use crate::goals::Bar;

const OBJECTIVE: &str = "Show PR status at both sidebar widths without covering the branch name.";

#[derive(Clone, Copy)]
pub enum GoalView {
    Writing,
    Budget,
    BudgetSet,
    Starting,
    StartFailed,
    Active,
    Details,
    NoBudget,
    Paused,
    Blocked,
    Limited,
    OverBudget,
    RaiseBudget,
    Met,
    Checking,
    PauseFailed,
}

pub fn goal_heading(view: GoalView) -> Undecided {
    Undecided::new(move |window, cx| {
        let mut bar = Bar { offered: true, ..Bar::default() };
        let start = GoalChange::Start { objective: OBJECTIVE.into(), budget_tokens: None };
        match view {
            GoalView::Writing => {}
            GoalView::Budget => {
                bar.editing = Some(cx.new(|cx| InputState::new(window, cx).default_value("20000")));
            }
            GoalView::BudgetSet => bar.draft_budget = Some(20_000),
            GoalView::Starting => bar.pending = Some(start),
            GoalView::StartFailed => bar.failed = Some(start),
            GoalView::Active
            | GoalView::Details
            | GoalView::NoBudget
            | GoalView::Paused
            | GoalView::Blocked
            | GoalView::Limited
            | GoalView::OverBudget
            | GoalView::RaiseBudget
            | GoalView::Met
            | GoalView::Checking
            | GoalView::PauseFailed => {
                bar.goal = Some(example(view));
                bar.open = !matches!(view, GoalView::Active | GoalView::Checking);
                if matches!(view, GoalView::RaiseBudget) {
                    bar.editing = Some(cx.new(|cx| InputState::new(window, cx).default_value("30000")));
                }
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
        GoalView::Blocked => GoalStatus::Blocked,
        GoalView::Limited => GoalStatus::Limited,
        GoalView::OverBudget | GoalView::RaiseBudget => GoalStatus::OverBudget,
        GoalView::Met => GoalStatus::Met,
        GoalView::Checking
        | GoalView::Active
        | GoalView::Writing
        | GoalView::Budget
        | GoalView::BudgetSet
        | GoalView::Starting
        | GoalView::StartFailed
        | GoalView::Details
        | GoalView::NoBudget
        | GoalView::PauseFailed => GoalStatus::Active,
    };
    let (used_tokens, seconds) = if status == GoalStatus::Met {
        (14_280, 695)
    } else if status == GoalStatus::OverBudget {
        (20_125, 1112)
    } else {
        (8_420, 372)
    };
    Goal {
        created_at: Some(17),
        objective: OBJECTIVE.into(),
        status,
        budget_tokens: (!matches!(view, GoalView::NoBudget)).then_some(20_000),
        used_tokens,
        used_seconds: Some(seconds),
        turns: None,
    }
}
