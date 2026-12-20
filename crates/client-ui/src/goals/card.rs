use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Div, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use look::{ButtonKind, ControlSize, IconSize, Reach, Space, Type, Typeset as _};
use protocol::capability::turns::GoalStatus;
use protocol::model::MessageId;

use super::heading::{Controls, detail};
use super::{Action, Bar, Indicator, Usage};
use crate::{CardLocation, CardReview, CardVisibility, Response, TranscriptCard};

#[derive(Clone, PartialEq, Eq)]
pub struct Blocked {
    objective: SharedString,
    usage: Usage,
    waiting: bool,
}

enum Place {
    InChat(Box<dyn FnOnce(CardVisibility)>),
    AboveComposer,
}

impl Bar {
    pub fn blocked_card(&self, placed: Option<&MessageId>) -> Option<(&MessageId, Blocked)> {
        if !self.offered || self.unsupported.is_some() || self.held.get() {
            return None;
        }
        let reply = self.goal.as_ref()?.reply.as_ref()?;
        // /goal reveals an existing card in the transcript. Otherwise keep the open card above the composer.
        if self.open && placed != Some(reply) {
            return None;
        }
        Some((reply, self.blocked()?))
    }

    pub(super) fn blocked(&self) -> Option<Blocked> {
        let goal = self.goal.as_ref().filter(|g| g.status == GoalStatus::Blocked)?;
        Some(Blocked::new(goal.objective.clone(), Usage::from(goal), self.pending.is_some()))
    }

    /// A reply arriving between pointer down and up mustn't move the button being pressed.
    pub(super) fn keep_in_place(&self, card: look::Card, window: &Window) -> Div {
        let held = self.held.clone();
        let released = self.held.clone();
        let release = move |window: &mut Window| {
            if released.replace(false) {
                window.refresh();
            }
        };
        let outside = release.clone();
        above_composer(card, window)
            .capture_any_mouse_down(move |event, _, _| {
                if event.button == MouseButton::Left {
                    held.set(true);
                }
            })
            .capture_any_mouse_up(move |event, window, _| {
                if event.button == MouseButton::Left {
                    release(window);
                }
            })
            .on_mouse_up_out(MouseButton::Left, move |_, window, _| outside(window))
    }
}

pub fn above_composer(card: impl IntoElement, window: &Window) -> Div {
    div()
        .w_full()
        .flex_none()
        .when(Reach::of(window) == Reach::Handheld, |row| row.px(Space::Large))
        .py(Space::Small)
        .child(card)
}

impl Blocked {
    const INDICATOR: Indicator = Indicator::Status(GoalStatus::Blocked);

    pub(crate) fn new(objective: impl Into<SharedString>, usage: Usage, waiting: bool) -> Self {
        Self { objective: objective.into(), usage, waiting }
    }

    pub fn draw(
        &self,
        press: impl Fn(Action, &mut Window, &mut App) + 'static,
        report: impl FnOnce(Option<CardLocation>) + 'static,
        window: &Window,
        cx: &App,
    ) -> look::Card {
        self.full(
            &Controls::new(press, self.waiting, window),
            Place::InChat(Box::new(move |shown| report(shown.actions_away))),
            window,
            cx,
        )
    }

    fn full(&self, controls: &Controls, place: Place, window: &Window, cx: &App) -> look::Card {
        let objective = if matches!(place, Place::AboveComposer) {
            div()
                .id("goal-objective")
                .max_h(px(crate::TRAY_ROWS_MOST_HEIGHT))
                .overflow_y_scroll()
                .child(self.objective.clone())
                .into_any_element()
        } else {
            self.objective.clone().into_any_element()
        };
        let (mut body, usage) = content(objective, self.usage, window, cx);
        let actions = h_flex().w_full().gap(Space::Small);
        let actions = if controls.handheld {
            body = body.child(usage);
            actions.justify_end()
        } else {
            actions.child(usage.flex_1())
        };
        let actions = controls.responses(actions, false);
        let (response, end) = match place {
            Place::AboveComposer => (Response::Waiting(actions), Some(controls.fold(true))),
            Place::InChat(report) => (Response::Pinned(actions, report), None),
        };
        card(Self::INDICATOR, body, response, end, window, cx).id("goal-card")
    }

    pub(crate) fn here(
        &self,
        open: bool,
        press: impl Fn(Action, &mut Window, &mut App) + 'static,
        window: &Window,
        cx: &App,
    ) -> look::Card {
        let controls = &Controls::new(press, self.waiting, window);
        if open {
            self.full(controls, Place::AboveComposer, window, cx)
        } else {
            self.compact(controls.fold(false), controls, window, cx).in_card()
        }
    }

    pub fn away(
        &self,
        location: CardLocation,
        press: impl Fn(Action, &mut Window, &mut App) + 'static,
        window: &Window,
        cx: &App,
    ) -> CardReview {
        let jump = look::icon_button("review-goal", ButtonKind::Outlined, ControlSize::Regular, location.arrow())
            .accessibility_label("Jump to goal card")
            .tooltip("Jump to goal card");
        self.compact(jump, &Controls::new(press, self.waiting, window), window, cx)
    }

    fn compact(&self, button: look::Button, controls: &Controls, window: &Window, cx: &App) -> CardReview {
        let mark = Self::INDICATOR.icon(IconSize::Regular, window, cx);
        let gap = if controls.handheld { Space::XSmall } else { Space::Small };
        let actions = controls.responses(h_flex().flex_none().gap(gap), controls.handheld);
        CardReview::with_actions(mark, Self::INDICATOR.title(), self.objective.clone(), button, actions)
    }
}

impl Controls {
    fn responses(&self, row: Div, short: bool) -> Div {
        let size = ControlSize::Regular;
        let resume = look::button("resume-goal", ButtonKind::Main, size, if short { "Resume" } else { "Resume goal" });
        row.child(self.clear(size, short)).child(self.bind(resume, Action::Resume))
    }

    fn fold(&self, open: bool) -> look::Button {
        let (size, icon, label) = if open {
            (ControlSize::Small, IconName::ChevronDown, "Collapse goal")
        } else {
            (ControlSize::Regular, IconName::ChevronUp, "Expand goal")
        };
        let button =
            look::icon_button("open-goal", ButtonKind::Quiet, size, icon).accessibility_label(label).tooltip(label);
        self.bind(button, Action::Toggle)
    }
}

pub fn met(objective: impl IntoElement, usage: Usage, window: &Window, cx: &App) -> look::Card {
    let (body, usage) = content(objective, usage, window, cx);
    card(Indicator::Status(GoalStatus::Met), body.child(usage), Response::Summary, None, window, cx)
}

fn content(objective: impl IntoElement, usage: Usage, window: &Window, cx: &App) -> (Div, Div) {
    let body = v_flex().gap(Space::XSmall).child(div().typeset(Type::Body, window).child(objective));
    (body, detail(usage.text(), look::colors(cx).text_muted, window))
}

fn card(
    indicator: Indicator,
    body: Div,
    response: Response,
    end: Option<look::Button>,
    window: &Window,
    cx: &App,
) -> look::Card {
    let mark = indicator.icon(IconSize::Large, window, cx);
    TranscriptCard::with_mark(mark, indicator.title(), body, response, end, window)
}
