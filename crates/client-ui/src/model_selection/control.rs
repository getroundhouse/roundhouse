use gpui_kit::base::motion::{Transition, transition};
use gpui_kit::component::{Icon, IconName, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Div, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role,
    StatefulInteractiveElement as _, Styled, TestSupportExt as _, Window, div,
};
use look::{
    ButtonKind, ControlSize, Corner, IconSize, IconSizing as _, Shaped as _, Space, Strength, Type, Typeset as _,
};

use super::SelectionLabel;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Chat,
    Workspace,
}

impl Target {
    pub(super) fn apply(self) -> &'static str {
        match self {
            Self::Chat => "Use in chat",
            Self::Workspace => "Use in workspace",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EmptyControl {
    #[default]
    Choose,
    Loading,
    NoAgents,
}

pub struct Control {
    pub target: Target,
    pub label: Option<SelectionLabel>,
    pub available: Vec<bool>,
    pub open: bool,
    pub preview: bool,
    pub empty: EmptyControl,
}

impl super::Choices {
    pub fn control(&self, target: Target, open: bool) -> Control {
        let label = self.current.as_ref().map(|s| self.label(s));
        let available = if self.has_visible_levels() {
            (0..self.levels().len()).map(|index| self.at(index).is_some()).collect()
        } else {
            Vec::new()
        };
        Control { target, label, available, open, preview: false, empty: self.empty_state() }
    }
}

impl Control {
    /// Only the inset numbers shrink before the model name has to give way.
    pub fn draw(
        self,
        window: &Window,
        cx: &App,
        choose: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
        open: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Div {
        let button = self.button(window, cx).with_caret().on_click(move |_, window, cx| open(window, cx));
        self.row(window, cx, None, choose, button)
    }

    pub(crate) fn button(&self, window: &Window, cx: &App) -> look::Button {
        let colors = look::colors(cx);
        let (id, hint) = match self.target {
            Target::Chat => ("model-picker", "Choose a model for this chat"),
            Target::Workspace => ("new-workspace-model", "Choose a model for this workspace"),
        };
        let mut details = h_flex().gap(Space::XSmall).typeset(Type::Detail, window).text_color(colors.text_muted);
        let mut title = match self.empty {
            EmptyControl::Loading => "Loading models…",
            EmptyControl::NoAgents => "No agents configured",
            EmptyControl::Choose => "Choose model",
        }
        .to_owned();
        if let Some(label) = &self.label {
            title.clone_from(&label.model);
            let dot = label.effort.is_some() && label.speed.is_some();
            details = details
                .children(label.effort.clone())
                .when(dot, |v| v.child("·"))
                .when_some(label.speed.clone(), |v, speed| v.child(div().text_color(colors.text).child(speed)));
        }
        look::button(id, ButtonKind::Borderless, ControlSize::Regular, title)
            .when_some(self.label.as_ref(), |button, label| button.accessibility_label(label.title()))
            .gives_way()
            .after(details)
            .on(self.open)
            .tooltip(hint)
    }

    pub(crate) fn row(
        self,
        window: &Window,
        cx: &App,
        pointed: Option<usize>,
        choose: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
        button: impl IntoElement,
    ) -> Div {
        let colors = look::colors(cx);
        let size = ControlSize::Small.height(window);
        let room = (ControlSize::Regular.height(window) - size) / 2.0;
        let number = self.label.and_then(|label| label.number).filter(|n| (1..=self.available.len()).contains(n));
        let compact = self.target == Target::Chat && !self.open;
        h_flex().min_w_0().corners(Corner::Control).bg(colors.raised).child(button).when(
            !self.available.is_empty(),
            |row| {
                row.pr(room).child(Track {
                    available: self.available,
                    number,
                    compact,
                    preview: self.preview,
                    pointed,
                    choose,
                })
            },
        )
    }
}

/// The model button shrinks at 1. Let the numbers reach their minimum width first.
const TRACK_GIVES_WAY_FIRST: f32 = 1000.0;

#[derive(IntoElement)]
struct Track<F: Fn(usize, &mut Window, &mut App) + Clone + 'static> {
    available: Vec<bool>,
    number: Option<usize>,
    compact: bool,
    preview: bool,
    pointed: Option<usize>,
    choose: F,
}

impl<F: Fn(usize, &mut Window, &mut App) + Clone + 'static> Track<F> {
    fn level(&self, i: usize, expanded: bool, window: &Window, cx: &App) -> impl IntoElement + Styled + use<F> {
        let colors = look::colors(cx);
        let selected = self.number == Some(i + 1);
        let enabled = self.available[i];
        // A click on the opening track mustn't pick a different number as it passes under the pointer.
        let active = enabled && (expanded || selected);
        let choose = self.choose.clone();
        let id = if self.compact && selected { "current-model-level" } else { "model-level" };
        h_flex()
            .id((id, i + 1))
            .test_support()
            .role(Role::Button)
            .aria_label(format!("Level {}", i + 1))
            .size(ControlSize::Small.height(window))
            .min_w(Space::Large)
            .justify_center()
            .corners(Corner::Control)
            .typeset(Type::Detail, window)
            .text_color(if enabled { colors.text_muted } else { colors.text_faint })
            .when(active, |v| v.cursor_pointer().on_click(move |_, window, cx| choose(i, window, cx)))
            .when(active && !selected, |v| {
                v.hover(move |s| s.bg(Strength::XXSoft.of(colors.text)).text_color(colors.text))
            })
            .when(self.pointed == Some(i + 1), |v| v.bg(Strength::XXSoft.of(colors.text)).text_color(colors.text))
            .when(selected, |v| v.bg(colors.brand).text_color(colors.on_main).emphasis())
            .child((i + 1).to_string())
    }
}

/// An icon, since a dash set as text sits below the middle of the slot.
fn no_level(window: &Window, cx: &App) -> impl IntoElement + Styled + use<> {
    h_flex()
        .id("no-model-level")
        .test_support()
        .role(Role::Label)
        .aria_label("No level")
        .size(ControlSize::Small.height(window))
        .min_w(Space::Large)
        .justify_center()
        .text_color(look::colors(cx).text_muted)
        .child(Icon::new(IconName::Minus).sized(IconSize::Small, window))
}

impl<F: Fn(usize, &mut Window, &mut App) + Clone + 'static> RenderOnce for Track<F> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut track = h_flex()
            .id("level-track")
            .test_support()
            .relative()
            .min_w(Space::Large)
            .overflow_hidden()
            .gap(look::EDGE)
            .corners(Corner::Control)
            .bg(look::colors(cx).pane);
        let progress = if self.compact {
            let hovered = window.use_state(cx, |_, _| false);
            track = track.on_hover(window.listener_for(&hovered, |hovered, over: &bool, _, cx| {
                *hovered = *over;
                cx.notify();
            }));
            let reveal = self.preview || *hovered.read(cx);
            transition("model-scale", f32::from(reveal), Transition::new(look::motion::PANEL), window, cx)
        } else {
            1.0
        };
        let ranked = self.number.is_some();
        let current = self.number.unwrap_or(1) - 1;
        if progress <= 0.0 {
            return if ranked {
                track.child(self.level(current, false, window, cx))
            } else {
                track.child(no_level(window, cx))
            };
        }
        // Clip the track from both ends so the selected number stays visible throughout the slide. With none selected,
        // the track opens from 1, which fades in under the dash.
        let last = self.available.len() - 1;
        let step = ControlSize::Small.height(window) + look::EDGE;
        let left = step * current * (1.0 - progress);
        let right = step * (last - current) * (1.0 - progress);
        let minimum = Space::Large.size() + (Space::Large.size() + look::EDGE) * last * progress;
        let levels = (0..=last).map(|i| {
            let past_edge = (left - step * i).max(right - step * (last - i));
            let opacity = (1.0 - 3.0 * (past_edge / step)).clamp(0.0, 1.0);
            self.level(i, progress >= 1.0, window, cx)
                .when(i == 0, |v| v.ml(-left))
                .when(i == last, |v| v.mr(-right))
                .opacity(if i == 0 && !ranked { progress } else { opacity })
        });
        let dash =
            (!ranked && progress < 1.0).then(|| no_level(window, cx).absolute().left_0().opacity(1.0 - progress));
        track.flex_shrink(TRACK_GIVES_WAY_FIRST).min_w(minimum).children(levels).children(dash)
    }
}

impl SelectionLabel {
    pub fn title(&self) -> String {
        std::iter::once(self.model.as_str())
            .chain(self.effort.as_deref())
            .chain(self.speed.as_deref())
            .collect::<Vec<_>>()
            .join(" ")
    }

    pub fn queued(self, window: &Window, cx: &App) -> Div {
        let title = self.effort.map_or_else(|| self.model.clone(), |effort| format!("{} {effort}", self.model));
        h_flex()
            .min_w_0()
            .gap(Space::Small)
            .child(super::picker::detail(title, window, cx).min_w_0().truncate())
            .when_some(self.speed, |r, s| {
                r.child(super::picker::detail("·", window, cx)).child(super::picker::detail(s, window, cx))
            })
            .children(self.number.map(|n| super::picker::number(n, false, window, cx)))
    }
}
