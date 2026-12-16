//! A goal and a shortcut to questions elsewhere in the same chat.

use gpui_kit::{App, IntoElement as _, Window};
use look::on_boards::Undecided;

use super::goals::{GoalView, OBJECTIVE, blocked, goal_heading};
use crate::{CardLocation, CardReview, FrontReminder, QuestionReview};

const REVIEW: QuestionReview = QuestionReview { count: 3, more: false, location: CardLocation::Above, target: 0 };

#[derive(Clone, Copy)]
pub enum Reminders {
    Running,
    Both,
    QuestionsInFront,
    GoalInFront,
}

pub fn goal_and_questions(which: Reminders) -> Undecided {
    Undecided::new(move |window, cx| {
        let front = match which {
            Reminders::Running => {
                return REVIEW
                    .beside_running_goal(goal_heading(GoalView::Active), |_, _| {}, window, cx)
                    .into_any_element();
            }
            Reminders::Both | Reminders::QuestionsInFront => FrontReminder::Questions,
            Reminders::GoalInFront => FrontReminder::Goal,
        };
        let goal = blocked(OBJECTIVE).away(CardLocation::Above, |_, _, _| {}, window, cx);
        questions(window, cx).with_blocked_goal(goal, front, |_, _| {}, window, cx)
    })
}

pub(super) fn questions(window: &Window, cx: &App) -> CardReview {
    REVIEW.row("What should the PR badge show?", window, cx)
}
