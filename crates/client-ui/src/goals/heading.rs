use std::rc::Rc;

use client_core::goals::objective;
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled, Window, div,
};
use look::{ButtonKind, ControlSize, Hand as _, IconSize, InRegion as _, Reach, Region, Space, Type, Typeset as _};
use protocol::capability::turns::{Goal, GoalStatus};
use protocol::client::chat_controls::GoalChange;

use super::{Action, Bar, Indicator, Usage};

type Press = Rc<dyn Fn(Action, &mut Window, &mut App)>;

pub(super) struct Controls {
    press: Press,
    pub(super) handheld: bool,
    waiting: bool,
    checking: bool,
}

impl Controls {
    pub(super) fn new(press: impl Fn(Action, &mut Window, &mut App) + 'static, waiting: bool, window: &Window) -> Self {
        Self { press: Rc::new(press), handheld: Reach::of(window) == Reach::Handheld, waiting, checking: false }
    }

    pub(super) fn bind(&self, button: look::Button, action: Action) -> look::Button {
        let press = self.press.clone();
        button.off(self.waiting).on_click(move |_, window, cx| press(action, window, cx))
    }

    pub(super) fn clear(&self, size: ControlSize, short: bool) -> look::Button {
        let label = if short { "Clear" } else { "Clear goal" };
        self.bind(look::button("clear-goal", ButtonKind::Quiet, size, label), Action::Clear)
    }

    fn actions(&self, bar: &Bar) -> Vec<look::Button> {
        let command = |id, words, icon, label| {
            if self.handheld {
                look::icon_button(id, ButtonKind::Borderless, ControlSize::Small, icon).accessibility_label(label)
            } else {
                look::button(id, ButtonKind::Borderless, ControlSize::Small, words).icon(icon)
            }
        };
        let mut actions = Vec::new();
        if self.checking {
            return actions;
        }
        match bar.status() {
            None | Some(GoalStatus::Unknown | GoalStatus::Proposed | GoalStatus::Met) => return actions,
            Some(GoalStatus::Active) => {
                let pause = if bar.pause_failed() {
                    button("retry-pause", "Try again")
                } else {
                    command("pause-goal", "Pause", IconName::Pause, "Pause goal")
                };
                actions.push(self.bind(pause, Action::Pause));
            }
            Some(GoalStatus::Paused | GoalStatus::Limited) => {
                actions
                    .push(self.bind(command("resume-goal", "Resume", IconName::Play, "Resume goal"), Action::Resume));
            }
            Some(GoalStatus::OverBudget | GoalStatus::Blocked) => {}
        }
        let (chevron, label) =
            if bar.open { (IconName::ChevronDown, "Collapse goal") } else { (IconName::ChevronUp, "Expand goal") };
        actions.push(self.bind(
            look::icon_button("open-goal", ButtonKind::Quiet, ControlSize::Small, chevron).accessibility_label(label),
            Action::Toggle,
        ));
        actions
    }
}

impl Bar {
    pub fn running(&self) -> bool {
        self.status() == Some(GoalStatus::Active)
    }

    pub fn in_tray(&self, window: &Window) -> bool {
        Reach::of(window) == Reach::Desk && self.running()
    }

    fn starting(&self) -> bool {
        matches!(self.pending, Some(GoalChange::Start { .. })) && self.goal.is_none()
    }

    fn pause_failed(&self) -> bool {
        matches!(self.failed, Some(GoalChange::Pause { .. })) && self.status() == Some(GoalStatus::Active)
    }

    fn indicator(&self, checking: bool) -> Indicator {
        if checking {
            return Indicator::Status(GoalStatus::Unknown);
        }
        match self.status() {
            None if self.starting() => Indicator::Starting,
            None if self.failed.is_some() => Indicator::StartFailed,
            None => Indicator::Draft,
            Some(GoalStatus::Active) if self.pause_failed() => Indicator::PauseFailed,
            Some(status) => Indicator::Status(status),
        }
    }

    pub fn heading(
        &self,
        text: &str,
        connected: bool,
        press: impl Fn(Action, &mut Window, &mut App) + 'static,
        window: &Window,
        cx: &App,
    ) -> Option<AnyElement> {
        if !self.offered
            || self.unsupported.is_some()
            || (self.goal.is_none() && objective(text).is_none() && !self.starting())
        {
            return None;
        }
        if connected && let Some(blocked) = self.blocked() {
            let card = blocked.here(self.open, press, window, cx);
            return Some(self.keep_in_place(card, window).into_any_element());
        }
        let controls = Controls {
            checking: !connected && self.goal.is_some(),
            ..Controls::new(press, self.pending.is_some() || !connected, window)
        };
        let tray = self.in_tray(window);
        let heading = v_flex().region(Region::Goal).w_full().flex_none().gap(Space::XSmall);
        let heading = if tray {
            heading.px(Space::Medium).py(Space::Small).bg(look::colors(cx).inset)
        } else {
            heading.px(if controls.handheld { Space::Large } else { Space::XLarge }).py(Space::Medium)
        };
        let size = if tray { IconSize::Regular } else { IconSize::Large };
        let mut heading = heading.child(self.row(&controls, size, window, cx));
        if controls.checking {
            return Some(heading.into_any_element());
        }
        if let Some(goal) = &self.goal
            && self.open
        {
            heading = heading.child(
                div()
                    .id("goal-objective")
                    .max_h(gpui_kit::px(crate::TRAY_ROWS_MOST_HEIGHT))
                    .overflow_y_scroll()
                    .typeset(Type::Body, window)
                    .text_color(look::colors(cx).text)
                    .child(goal.objective.clone()),
            );
            heading = heading.child(self.details(goal, &controls, window, cx));
        } else if self.goal.is_none() && self.failed.is_some() {
            heading = heading.child(detail(
                "Your draft is still in the composer. Send it to try again.",
                look::colors(cx).text_muted,
                window,
            ));
        }
        Some(heading.into_any_element())
    }

    fn row(&self, controls: &Controls, size: IconSize, window: &Window, cx: &App) -> gpui_kit::Div {
        let indicator = self.indicator(controls.checking);
        let icon = indicator.icon(size, window, cx);
        let toggle = !controls.waiting
            && self
                .status()
                .is_some_and(|status| !matches!(status, GoalStatus::Met | GoalStatus::Unknown | GoalStatus::Proposed));
        let click = controls.press.clone();
        let title = h_flex()
            .id("goal-title")
            .min_w_0()
            .flex_1()
            .gap(Space::Small)
            .when(toggle, |line| {
                line.hand().aria_expanded(self.open).on_click(move |_, window, cx| click(Action::Toggle, window, cx))
            })
            .child(h_flex().size(look::Size::Inline.width(window)).flex_none().justify_center().child(icon))
            .child(indicator.composer_label(window, cx).flex_none().emphasis())
            .children(self.headline(controls, window, cx));
        h_flex().w_full().gap(Space::Small).items_center().child(title).children(controls.actions(self))
    }

    fn headline(&self, controls: &Controls, window: &Window, cx: &App) -> Option<AnyElement> {
        if self.open && !controls.checking {
            return None;
        }
        let colors = look::colors(cx);
        let objective = self.goal.as_ref().map(|g| g.objective.as_str()).or({
            if let Some(GoalChange::Start { objective, .. }) = &self.pending { Some(objective.as_str()) } else { None }
        });
        if let Some(text) = objective {
            return Some(
                div()
                    .typeset(Type::Body, window)
                    .text_color(colors.text)
                    .child(text.replace(['\n', '\r'], " "))
                    .emphasis()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .into_any_element(),
            );
        }
        (!controls.handheld && self.failed.is_none()).then(|| {
            detail("Send to start working across turns", colors.text_muted, window)
                .min_w_0()
                .truncate()
                .into_any_element()
        })
    }

    fn details(&self, goal: &Goal, controls: &Controls, window: &Window, cx: &App) -> AnyElement {
        let muted = look::colors(cx).text_muted;
        let (hint, can_clear) = match self.status() {
            Some(GoalStatus::Paused) => (Some("Resume when you want Codex to work on this goal again."), true),
            Some(GoalStatus::Limited) => (Some("Resume once your account has usage available again."), true),
            Some(GoalStatus::Active) if self.pause_failed() => {
                (Some("Codex may still start another turn. Try pausing again."), true)
            }
            Some(GoalStatus::Active | GoalStatus::OverBudget) => (None, true),
            Some(GoalStatus::Blocked | GoalStatus::Met | GoalStatus::Proposed | GoalStatus::Unknown) | None => {
                (None, false)
            }
        };
        v_flex()
            .w_full()
            .gap(Space::Small)
            .pt(Space::XSmall)
            .when_some(hint, |body, why| body.child(detail(why, muted, window)))
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .gap(Space::Small)
                    .child(detail(Usage::from(goal).text(), muted, window))
                    .when(can_clear, |row| {
                        row.child(h_flex().ml_auto().child(controls.clear(ControlSize::Small, false)))
                    }),
            )
            .into_any_element()
    }
}

pub(super) fn detail(text: impl Into<SharedString>, ink: Hsla, window: &Window) -> gpui_kit::Div {
    div().typeset(Type::Detail, window).text_color(ink).child(text.into())
}

fn button(id: &'static str, label: impl Into<SharedString>) -> look::Button {
    look::button(id, ButtonKind::Quiet, ControlSize::Small, label)
}
