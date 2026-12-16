//! A goal and a shortcut to questions elsewhere in the same chat.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{AnyElement, App, Div, IntoElement, ParentElement as _, Styled as _, Window, div};
use look::on_boards::Undecided;
use look::{ButtonKind, ControlSize, IconSize, IconSizing as _, Space, Type, Typeset as _};
use protocol::capability::turns::GoalStatus;

use super::goals::{GoalPlace, GoalView, OBJECTIVE, blocked, blocked_controls, goal_heading};
use crate::goals::Indicator;
use crate::{CardLocation, CardReview, TranscriptCard};

const BLOCKED: Indicator = Indicator::Status(GoalStatus::Blocked);

#[derive(Clone, Copy)]
pub enum Reminders {
    Running,
    Both,
    QuestionsInFront,
    GoalInFront,
}

pub fn goal_and_questions(which: Reminders) -> Undecided {
    Undecided::new(move |window, cx| match which {
        Reminders::Running => running(window, cx).into_any_element(),
        Reminders::Both => {
            let goal = blocked(OBJECTIVE).away(CardLocation::Above, |_, _, _| {}, window, cx);
            look::transcript_card().child(questions(window, cx)).rule().child(goal).into_any_element()
        }
        Reminders::QuestionsInFront => {
            let goal = behind(BLOCKED.icon(IconSize::Regular, window, cx), BLOCKED.title(), window, cx);
            layered(goal, questions(window, cx).in_card()).into_any_element()
        }
        Reminders::GoalInFront => {
            let questions = behind(mark(window, cx), "3 questions", window, cx);
            layered(questions, blocked_controls(GoalPlace::Away(CardLocation::Above))).into_any_element()
        }
    })
}

fn mark(window: &Window, cx: &App) -> AnyElement {
    Icon::new(Lucide::MessageCircleQuestionMark)
        .sized(IconSize::Regular, window)
        .text_color(look::colors(cx).needs_you)
        .into_any_element()
}

pub(super) fn questions(window: &Window, cx: &App) -> CardReview {
    TranscriptCard::review(
        "questions",
        mark(window, cx),
        "3 questions",
        "What should the PR badge show?",
        CardLocation::Above,
    )
}

fn running(window: &Window, cx: &App) -> Div {
    let bar = goal_heading(GoalView::Active);
    let question = Icon::new(Lucide::MessageCircleQuestionMark).text_color(look::colors(cx).needs_you);
    let jump = look::button("review-questions", ButtonKind::Outlined, ControlSize::Regular, "3")
        .icon(question)
        .after(Icon::new(Lucide::ArrowUp).sized(IconSize::Regular, window))
        .accessibility_label("Review 3 questions above");
    h_flex().w_full().child(div().min_w_0().flex_1().ml(-Space::Large.size()).child(bar)).child(jump)
}

fn behind(icon: AnyElement, title: &'static str, window: &Window, cx: &App) -> Div {
    let row = h_flex()
        .gap(Space::Small)
        .typeset(Type::Detail, window)
        .child(icon)
        .child(div().emphasis().child(title))
        .child(div().flex_1())
        .child(
            Icon::new(Lucide::ChevronsUpDown).sized(IconSize::Regular, window).text_color(look::colors(cx).text_muted),
        );
    div().mx(Space::Medium).child(look::transcript_card().child(row))
}

fn layered(tab: Div, front: impl IntoElement) -> Div {
    v_flex().w_full().child(tab).child(div().mt(-Space::Small.size()).child(front))
}
