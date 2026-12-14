//! What stays under the reply that asked for help, even after another goal has started.
use client_ui::goals::{self, Usage};
use client_ui::on_boards::{GOAL_OBJECTIVE, GoalCard, goal_card};
use gpui_kit::assets::IconName;
use gpui_kit::component::v_flex;
use gpui_kit::{IntoElement as _, ParentElement as _, Styled as _, div};
use look::on_boards::Undecided;
use look::{Space, Type, Typeset as _};

use crate::call_line;

#[derive(Clone, Copy)]
pub enum GoalOutcome {
    Resumed,
    Cleared,
    ResumedWithoutTime,
    ClearedWithoutTime,
}

impl GoalOutcome {
    fn note(self) -> &'static str {
        match self {
            Self::Resumed => "Resumed 4m later",
            Self::Cleared => "Cleared 2m later",
            Self::ResumedWithoutTime => "Resumed",
            Self::ClearedWithoutTime => "Cleared",
        }
    }
}

const AT_BLOCK: &str = "When blocked · 8,420 tokens · 6m 12s";
const TITLE: &str = "Goal was blocked";

pub fn goal_history(outcome: GoalOutcome, open: bool) -> Undecided {
    Undecided::new(move |window, cx| {
        let note = outcome.note();
        let line = call_line("past-goal", IconName::Goal, TITLE)
            .set_apart(note)
            .accessibility_label(format!("{TITLE}. {note}"))
            .copies(GOAL_OBJECTIVE)
            .open(open);
        let row = v_flex().w_full().typeset(Type::Body, window).gap(Space::XSmall).child(line);
        if !open {
            return row.into_any_element();
        }
        let details = v_flex()
            .gap(Space::XSmall)
            .child(div().child(GOAL_OBJECTIVE))
            .child(div().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted).child(AT_BLOCK));
        row.child(look::transcript_card().child(details)).into_any_element()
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
