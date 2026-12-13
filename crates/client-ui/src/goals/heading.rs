use std::rc::Rc;

use client_core::goals::objective;
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled, Window, div,
};
use look::{
    ButtonKind, ControlSize, FieldKind, Hand as _, IconSize, IconSizing as _, InRegion as _, Reach, Region, Space,
    Type, Typeset as _,
};
use protocol::capability::turns::{Goal, GoalStatus};
use protocol::client::agent::GoalChange;
use written_counts::whole;

use super::{Action, Bar};

type Press = Rc<dyn Fn(Action, &mut Window, &mut App)>;

struct Controls {
    press: Press,
    handheld: bool,
    waiting: bool,
    checking: bool,
}

impl Controls {
    fn bind(&self, button: look::Button, action: Action) -> look::Button {
        let press = self.press.clone();
        button.off(self.waiting).on_click(move |_, window, cx| press(action, window, cx))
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
        if self.checking || bar.editing.is_some() || bar.starting() {
            return actions;
        }
        match bar.status() {
            None if bar.failed.is_some() => return actions,
            None => {
                let button = match bar.draft_budget {
                    None => button("add-budget", "Set budget"),
                    Some(amount) => button("edit-budget", format!("Budget · {} tokens", whole(amount))),
                };
                return vec![self.bind(button, Action::Edit)];
            }
            Some(GoalStatus::Met) => return vec![self.bind(button("dismiss-goal", "Dismiss"), Action::Clear)],
            Some(GoalStatus::Active) => {
                let pause = if bar.pause_failed() {
                    button("retry-pause", "Try again")
                } else {
                    command("pause-goal", "Pause", IconName::Pause, "Pause goal")
                };
                actions.push(self.bind(pause, Action::Pause));
            }
            Some(GoalStatus::Paused | GoalStatus::Blocked | GoalStatus::Limited) => {
                actions
                    .push(self.bind(command("resume-goal", "Resume", IconName::Play, "Resume goal"), Action::Resume));
            }
            Some(GoalStatus::OverBudget) => {}
            Some(GoalStatus::Unknown | GoalStatus::Proposed) => return actions,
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
    fn starting(&self) -> bool {
        matches!(self.pending, Some(GoalChange::Start { .. })) && self.goal.is_none()
    }

    fn pause_failed(&self) -> bool {
        matches!(self.failed, Some(GoalChange::Pause { .. })) && self.status() == Some(GoalStatus::Active)
    }

    fn label(&self, cx: &App) -> (IconName, &'static str, Hsla) {
        let colors = look::colors(cx);
        match self.status() {
            None if self.starting() => (IconName::Goal, "Starting goal…", colors.text_muted),
            None if self.failed.is_some() => (IconName::TriangleAlert, "Couldn’t start goal", colors.error),
            None => (IconName::Goal, "Set goal", colors.current),
            Some(GoalStatus::Active) if self.pause_failed() => {
                (IconName::TriangleAlert, "Couldn’t pause goal", colors.error)
            }
            Some(GoalStatus::Active) => (IconName::Goal, "Goal", colors.current),
            Some(GoalStatus::Paused) => (IconName::Pause, "Goal paused", colors.text_muted),
            Some(GoalStatus::Blocked) => (IconName::TriangleAlert, "Goal blocked", colors.warning),
            Some(GoalStatus::Limited) => (IconName::TriangleAlert, "Usage limit reached", colors.warning),
            Some(GoalStatus::OverBudget) => (IconName::TriangleAlert, "Goal budget reached", colors.warning),
            Some(GoalStatus::Met) => (IconName::CircleCheck, "Goal met", colors.done),
            Some(GoalStatus::Proposed | GoalStatus::Unknown) => (IconName::Goal, "Checking goal…", colors.text_muted),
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
        let controls = Controls {
            press: Rc::new(press),
            handheld: Reach::of(window) == Reach::Handheld,
            waiting: self.pending.is_some() || !connected,
            checking: !connected && self.goal.is_some(),
        };
        let row = self.row(&controls, window, cx);
        let mut heading = v_flex()
            .region(Region::Goal)
            .w_full()
            .flex_none()
            .px(if controls.handheld { Space::Large } else { Space::XLarge })
            .py(Space::Medium)
            .gap(Space::XSmall)
            .child(row);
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
            if self.editing.is_none() {
                heading = heading.child(self.details(goal, &controls, window, cx));
            }
        } else if self.goal.is_none() && self.failed.is_some() {
            heading = heading.child(detail(
                "Your draft is still in the composer. Send it to try again.",
                look::colors(cx).text_muted,
                window,
            ));
        }
        if let Some(input) = &self.editing {
            heading = heading.child(self.budget(input, &controls, window, cx));
        }
        Some(heading.into_any_element())
    }

    fn row(&self, controls: &Controls, window: &Window, cx: &App) -> gpui_kit::Div {
        let (icon, label, ink) = if controls.checking {
            (IconName::Goal, "Checking goal…", look::colors(cx).text_muted)
        } else {
            self.label(cx)
        };
        let toggle = !controls.waiting
            && self.editing.is_none()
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
            .child(
                h_flex()
                    .size(look::Size::Inline.width(window))
                    .flex_none()
                    .justify_center()
                    .child(Icon::new(icon).sized(IconSize::Large, window).text_color(ink)),
            )
            .child(detail(label, ink, window).flex_none().emphasis())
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
        let (hint, edit) = match self.status() {
            Some(GoalStatus::Paused) => (Some("Resume when you want Codex to work on this goal again."), true),
            Some(GoalStatus::Blocked) => (Some("Check the last reply for what Codex needs before you resume."), true),
            Some(GoalStatus::Limited) => (Some("Resume once your account has usage available again."), true),
            Some(GoalStatus::OverBudget) => (Some("Raise the budget to keep working toward this goal."), true),
            Some(GoalStatus::Active) if self.pause_failed() => {
                (Some("Codex may still start another turn. Try pausing again."), true)
            }
            Some(GoalStatus::Active) => (None, true),
            Some(GoalStatus::Met | GoalStatus::Proposed | GoalStatus::Unknown) | None => (None, false),
        };
        let label = if self.status() == Some(GoalStatus::OverBudget) {
            "Raise budget"
        } else if goal.budget_tokens.is_some() {
            "Change budget"
        } else {
            "Set budget"
        };
        v_flex()
            .w_full()
            .gap(Space::Small)
            .pt(Space::XSmall)
            .when_some(hint, |body, why| body.child(detail(why, muted, window)))
            .child(h_flex().w_full().flex_wrap().gap(Space::Small).child(detail(usage(goal), muted, window)).when(
                edit,
                |row| {
                    row.child(
                        h_flex()
                            .ml_auto()
                            .gap(Space::Small)
                            .child(controls.bind(button("clear-goal", "Clear goal"), Action::Clear))
                            .child(controls.bind(
                                look::button("budget", ButtonKind::Outlined, ControlSize::Small, label),
                                Action::Edit,
                            )),
                    )
                },
            ))
            .into_any_element()
    }

    fn budget(
        &self,
        input: &gpui_kit::Entity<gpui_kit::component::input::InputState>,
        controls: &Controls,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let label = match self.goal.as_ref() {
            Some(goal) => format!("{} tokens used. Set a higher total.", whole(goal.used_tokens)),
            None => "Token budget (optional)".to_owned(),
        };
        let muted = look::colors(cx).text_muted;
        v_flex()
            .gap(Space::Small)
            .child(detail(label, muted, window))
            .child(
                h_flex()
                    .w_full()
                    .gap(Space::Small)
                    .child(look::field("tokens", input, FieldKind::Boxed, ControlSize::Small).grows())
                    .child(controls.bind(button("cancel-budget", "Cancel"), Action::Cancel))
                    .child(controls.bind(
                        look::button("save-budget", ButtonKind::Outlined, ControlSize::Small, "Apply"),
                        Action::Apply,
                    )),
            )
            .child(detail("The last request can take you over budget.", muted, window))
            .into_any_element()
    }
}

fn detail(text: impl Into<SharedString>, ink: Hsla, window: &Window) -> gpui_kit::Div {
    div().typeset(Type::Detail, window).text_color(ink).child(text.into())
}

fn button(id: &'static str, label: impl Into<SharedString>) -> look::Button {
    look::button(id, ButtonKind::Quiet, ControlSize::Small, label)
}

fn usage(goal: &Goal) -> String {
    let tokens = whole(goal.used_tokens);
    let amount = goal
        .budget_tokens
        .map_or_else(|| format!("{tokens} tokens"), |total| format!("{tokens} of {} tokens", whole(total)));
    match goal.used_seconds {
        Some(s) => format!("{amount} · {}m {}s", s / 60, s % 60),
        None => amount,
    }
}
