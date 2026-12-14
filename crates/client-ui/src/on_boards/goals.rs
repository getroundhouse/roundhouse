use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{IntoElement as _, ParentElement as _, Styled as _, div};
use look::on_boards::Undecided;
use look::{ButtonKind, ControlSize, IconSize, Reach, Space, Type, Typeset as _};
use protocol::capability::turns::{Goal, GoalStatus};
use protocol::client::agent::GoalChange;

use crate::goals::{Bar, Indicator};

const OBJECTIVE: &str = "Show PR status at both sidebar widths without covering the branch name.";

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
            GoalView::Starting => bar.pending = Some(start),
            GoalView::StartFailed => bar.failed = Some(start),
            GoalView::Active
            | GoalView::Details
            | GoalView::NoBudget
            | GoalView::Paused
            | GoalView::Limited
            | GoalView::OverBudget
            | GoalView::Met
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
        GoalView::Met => GoalStatus::Met,
        GoalView::Checking
        | GoalView::Active
        | GoalView::Writing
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

const CHECK: &str = "Verify PR status at both sidebar widths.";

#[derive(Clone, Copy)]
pub enum GoalCard {
    Blocked,
    Met,
}

pub fn goal_card(state: GoalCard) -> Undecided {
    Undecided::new(move |window, cx| {
        let (status, totals) = match state {
            GoalCard::Blocked => (GoalStatus::Blocked, "14,280 tokens · 11m 35s"),
            GoalCard::Met => (GoalStatus::Met, "18,720 tokens · 14m 09s"),
        };
        let indicator = Indicator::Status(status);
        let usage = div().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted).child(totals);
        let mut body = v_flex().gap(Space::XSmall).child(div().typeset(Type::Body, window).child(CHECK));
        let mut actions = h_flex().w_full().gap(Space::Small);
        if Reach::of(window) == Reach::Handheld {
            body = body.child(usage);
            actions = actions.justify_end();
        } else {
            actions = actions.child(usage.flex_1());
        }
        let actions = match state {
            GoalCard::Blocked => actions
                .child(look::button("clear", ButtonKind::Quiet, ControlSize::Regular, "Clear goal"))
                .child(look::button("resume", ButtonKind::Main, ControlSize::Regular, "Resume goal")),
            GoalCard::Met => actions.child(look::button("dismiss", ButtonKind::Quiet, ControlSize::Regular, "Dismiss")),
        };
        let mark = indicator.icon(IconSize::Large, window, cx);
        crate::TranscriptCard::with_mark(mark, indicator.title(), body, crate::Response::Waiting(actions), window)
            .into_any_element()
    })
}

pub fn review_blocked_goal() -> Undecided {
    Undecided::new(|window, cx| {
        let indicator = Indicator::Status(GoalStatus::Blocked);
        let review =
            look::button("review", ButtonKind::Outlined, ControlSize::Regular, "Review").icon(IconName::ArrowDown);
        let mut objective = div().flex_1();
        if Reach::of(window) != Reach::Handheld {
            objective = objective.truncate().text_color(look::colors(cx).text_muted).child(CHECK);
        }
        let line = h_flex()
            .w_full()
            .gap(Space::Medium)
            .typeset(Type::Body, window)
            .child(indicator.icon(IconSize::Regular, window, cx))
            .child(div().emphasis().child(indicator.title()))
            .child(objective)
            .child(review);
        look::transcript_card().child(line).into_any_element()
    })
}
