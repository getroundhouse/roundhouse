//! The shortcut counts questions, but moves one card at a time in transcript order.
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Div, InteractiveElement as _, IntoElement, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
};
use look::{ButtonKind, ControlSize, Hand as _, IconSize, IconSizing as _, Reach, Space, Type, Typeset as _};

use crate::{CardLocation, CardReview, TranscriptCard};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuestionReview {
    pub target: usize,
    pub(crate) count: usize,
    pub(crate) more: bool,
    pub(crate) location: CardLocation,
}

impl QuestionReview {
    /// Each pending card's size and position. None means as much of the card as fits is in view.
    pub fn next(cards: impl IntoIterator<Item = (usize, Option<CardLocation>)>) -> Option<Self> {
        let mut oldest = None;
        let mut next = None;
        let mut count = 0;
        let mut more = false;
        for (index, (size, position)) in cards.into_iter().enumerate() {
            if let Some(side) = position {
                count += size;
                oldest.get_or_insert((index, side));
                if more {
                    next.get_or_insert((index, side));
                }
            } else {
                more = true;
                next = None;
            }
        }
        let (target, location) = next.or(oldest)?;
        Some(Self { target, count, more, location })
    }

    pub fn server_requests(self) -> (Option<String>, CardLocation) {
        let label = match (self.count, self.more) {
            (1, false) => None,
            (1, true) => Some("1 more request".to_owned()),
            (n, false) => Some(format!("{n} requests")),
            (n, true) => Some(format!("{n} more requests")),
        };
        (label, self.location)
    }

    fn label(self) -> SharedString {
        match (self.count, self.more) {
            (1, false) => "Question".into(),
            (1, true) => "1 more question".into(),
            (n, false) => format!("{n} questions").into(),
            (n, true) => format!("{n} more questions").into(),
        }
    }

    pub fn row(self, preview: impl Into<SharedString>, window: &Window, cx: &App) -> CardReview {
        let mark = Icon::new(IconName::MessageCircleQuestionMark)
            .sized(IconSize::Regular, window)
            .text_color(look::colors(cx).needs_you)
            .into_any_element();
        TranscriptCard::review("questions", mark, self.label(), preview, self.location)
    }

    pub fn beside_running_goal(
        self,
        goal: impl IntoElement,
        review: impl Fn(&mut Window, &mut App) + 'static,
        window: &Window,
        cx: &App,
    ) -> Div {
        let question = Icon::new(IconName::MessageCircleQuestionMark).text_color(look::colors(cx).needs_you);
        let direction = match self.location {
            CardLocation::Above => "above",
            CardLocation::Below => "below",
        };
        let jump = look::button("review-questions", ButtonKind::Outlined, ControlSize::Regular, self.count.to_string())
            .icon(question)
            .after(Icon::new(self.location.arrow()).sized(IconSize::Regular, window))
            .accessibility_label(format!("Review {} {direction}", self.label().to_lowercase()))
            .on_click(move |_, window, cx| review(window, cx));
        h_flex().w_full().child(div().min_w_0().flex_1().ml(-Space::Large.size()).child(goal)).child(jump)
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum FrontReminder {
    #[default]
    Questions,
    Goal,
}

impl CardReview {
    /// On a phone the exposed title swaps the two rows. Only the front row has active controls.
    pub fn with_blocked_goal(
        self,
        goal: Self,
        front: FrontReminder,
        swap: impl Fn(FrontReminder, &mut App) + 'static,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        if Reach::of(window) != Reach::Handheld {
            return look::transcript_card().child(self).rule().child(goal).into_any_element();
        }
        let (shown, behind, next) = match front {
            FrontReminder::Questions => (self, goal, FrontReminder::Goal),
            FrontReminder::Goal => (goal, self, FrontReminder::Questions),
        };
        let row = h_flex()
            .gap(Space::Small)
            .typeset(Type::Detail, window)
            .child(behind.mark)
            .child(div().emphasis().child(behind.title.clone()))
            .child(div().flex_1())
            .child(
                Icon::new(IconName::ChevronsUpDown)
                    .sized(IconSize::Regular, window)
                    .text_color(look::colors(cx).text_muted),
            );
        let tab = div()
            .id("switch-reminders")
            .role(Role::Button)
            .aria_label(format!("Show {}", behind.title))
            .hand()
            .mx(Space::Medium)
            .on_click(move |_, _, cx| swap(next, cx))
            .test_support()
            .child(look::transcript_card().child(row));
        v_flex().w_full().child(tab).child(div().mt(-Space::Small.size()).child(shown.in_card())).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use CardLocation::{Above, Below};

    use super::*;

    #[test]
    fn a_group_is_one_jump_and_counts_every_pending_question() {
        let oldest = QuestionReview::next([(3, Some(Above)), (1, Some(Above))]).unwrap();
        assert_eq!(oldest.target, 0);
        assert_eq!(oldest.label(), "4 questions");
        let next = QuestionReview::next([(3, None), (1, Some(Below))]).unwrap();
        assert_eq!((next.target, next.location), (1, Below));
        assert_eq!(next.label(), "1 more question");
        let back = QuestionReview::next([(3, Some(Above)), (1, None)]).unwrap();
        assert_eq!((back.target, back.location), (0, Above));
        assert_eq!(back.label(), "3 more questions");
    }

    #[test]
    fn review_goes_forward_from_visible_cards_then_wraps_and_hides_when_every_card_is_visible() {
        let next = QuestionReview::next([(1, Some(Above)), (1, None), (1, None), (1, Some(Below))]).unwrap();
        assert_eq!((next.target, next.location), (3, Below));
        assert_eq!(next.label(), "2 more questions");
        assert_eq!(QuestionReview::next([(1, None), (1, None)]), None);
        assert_eq!(QuestionReview::next([]), None);
    }

    struct Reminders(FrontReminder);

    impl gpui_kit::Render for Reminders {
        fn render(&mut self, window: &mut Window, cx: &mut gpui_kit::Context<Self>) -> impl IntoElement {
            use crate::goals::{Blocked, Usage};
            let goal = Blocked::new("Check both widths.", Usage { tokens: 42, budget: None, seconds: None }, false)
                .away(Above, |_, _, _| {}, window, cx);
            let questions = QuestionReview::next([(3, Some(Above))]).unwrap().row("Which widths?", window, cx);
            let view = cx.weak_entity();
            questions.with_blocked_goal(
                goal,
                self.0,
                move |next, cx| {
                    let _ = view.update(cx, |view, cx| {
                        view.0 = next;
                        cx.notify();
                    });
                },
                window,
                cx,
            )
        }
    }

    #[gpui_kit::test]
    fn a_phone_toggles_the_front_row_and_a_desktop_has_both(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;
        cx.update(gpui_kit::init);
        for combination in [look::Combination::PHONE, look::Combination::COMPUTER] {
            cx.update(|cx| look::apply(combination, cx));
            let (_, cx) = cx.add_window_view(|window, _| {
                combination.give_to(window);
                Reminders(FrontReminder::Questions)
            });
            cx.run_until_parked();
            let controls = |cx: &mut gpui_kit::VisualTestContext| {
                cx.update(|window, _| {
                    ["questions", "resume-goal", "switch-reminders"].map(|id| !window.find_all(id).is_empty())
                })
            };
            if combination == look::Combination::COMPUTER {
                assert_eq!(controls(cx), [true, true, false]);
            } else {
                assert_eq!(controls(cx), [true, false, true]);
                for expected in [[false, true, true], [true, false, true]] {
                    cx.update(|window, cx| window.click("switch-reminders", cx));
                    cx.run_until_parked();
                    assert_eq!(controls(cx), expected);
                }
            }
        }
    }
}
