//! What stays under the reply that asked for help, even after another goal has started.
use client_ui::goals::{self, Usage};
use client_ui::on_boards::{GOAL_OBJECTIVE, GoalCard, goal_card};
use gpui_kit::assets::IconName;
use gpui_kit::component::v_flex;
use gpui_kit::{IntoElement as _, ParentElement as _, Styled as _, div};
use look::on_boards::Undecided;
use look::{Space, Type, Typeset as _};
use protocol::capability::turns::{GoalAction, GoalResolution};

use crate::call_line;
use crate::rows::goal::Stop;

#[derive(Clone, Copy)]
pub enum GoalOutcome {
    Resumed,
    Cleared,
    ResumedWithoutTime,
    ClearedWithoutTime,
}

pub fn goal_history(outcome: GoalOutcome, open: bool) -> Undecided {
    Undecided::new(move |window, cx| {
        let (action, wait_ms) = match outcome {
            GoalOutcome::Resumed => (GoalAction::Resumed, Some(240_000)),
            GoalOutcome::Cleared => (GoalAction::Cleared, Some(120_000)),
            GoalOutcome::ResumedWithoutTime => (GoalAction::Resumed, None),
            GoalOutcome::ClearedWithoutTime => (GoalAction::Cleared, None),
        };
        let stop = Stop {
            objective: GOAL_OBJECTIVE.into(),
            usage: Usage { tokens: 8_420, budget: None, seconds: Some(372) },
            resolution: GoalResolution { action, wait_ms },
        };
        let line = stop.line("past-goal").open(open);
        v_flex()
            .w_full()
            .typeset(Type::Body, window)
            .gap(Space::XSmall)
            .child(line)
            .children(open.then(|| stop.details(GOAL_OBJECTIVE, window, cx)))
            .into_any_element()
    })
}

#[derive(Clone, Copy)]
pub enum GoalProgress {
    Finished,
    BlockedAgain,
}

/// The same conversation, from the reply that led to the block to the next outcome.
pub fn goal_thread(next: GoalProgress) -> Undecided {
    Undecided::new(move |window, cx| {
        let exchange = v_flex()
            .typeset(Type::Body, window)
            .gap(Space::Large)
            .child(div().child("The badge fits in the wide sidebar. At the narrowest width, should I shorten the branch name or hide the badge?"))
            .child(goal_history(GoalOutcome::Resumed, false))
            .child(super::chat::yours("Shorten the branch name. Keep the badge visible."))
            .child(call_line("changed", IconName::FilePen, "Edited").summary("sidebar.rs").counts(6, 2));
        match next {
            GoalProgress::Finished => {
                let usage = Usage { tokens: 18_720, budget: None, seconds: Some(849) };
                exchange
                    .child(div().child("The badge stays visible at both widths. Long branch names end in an ellipsis."))
                    .child(goals::met(GOAL_OBJECTIVE, usage, window, cx))
            }
            GoalProgress::BlockedAgain => exchange
                .child(div().child("The name now fits. Should the badge show the PR number or just its status?"))
                .child(goal_card(GoalCard::BlockedAgain)),
        }
        .into_any_element()
    })
}
