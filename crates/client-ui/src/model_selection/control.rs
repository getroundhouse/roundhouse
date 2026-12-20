use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Div, InteractiveElement as _, IntoElement, ParentElement as _, Role, StatefulInteractiveElement as _,
    Styled as _, TestSupportExt as _, Window, div,
};
use look::{ButtonKind, ControlSize, Corner, Shaped as _, Space, Strength, Type, Typeset as _};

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

pub struct Control {
    pub target: Target,
    pub label: Option<SelectionLabel>,
    pub available: Vec<bool>,
    pub open: bool,
}

impl super::Choices {
    pub fn control(&self, target: Target, open: bool) -> Control {
        let label = self.current.as_ref().map(|s| self.label(s));
        let available = (0..self.levels().len()).map(|index| self.at(index).is_some()).collect();
        Control { target, label, available, open }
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
        let mut title = "Choose model".to_owned();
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
        &self,
        window: &Window,
        cx: &App,
        pointed: Option<usize>,
        choose: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
        button: impl IntoElement,
    ) -> Div {
        let colors = look::colors(cx);
        let size = ControlSize::Small.height(window);
        let room = (ControlSize::Regular.height(window) - size) / 2.0;
        let number = self.label.as_ref().and_then(|l| l.number);
        let track = h_flex().min_w_0().gap(look::EDGE).corners(Corner::Control).bg(colors.pane).children(
            self.available.iter().enumerate().map(|(i, &enabled)| {
                let selected = number == Some(i + 1);
                let choose = choose.clone();
                h_flex()
                    .id(("model-level", i + 1))
                    .test_support()
                    .role(Role::Button)
                    .aria_label(format!("Level {}", i + 1))
                    .size(size)
                    .min_w(Space::Large)
                    .justify_center()
                    .corners(Corner::Control)
                    .typeset(Type::Detail, window)
                    .text_color(if enabled { colors.text_muted } else { colors.text_faint })
                    .when(enabled, |v| v.cursor_pointer().on_click(move |_, window, cx| choose(i, window, cx)))
                    .when(enabled && !selected, |v| {
                        v.hover(move |s| s.bg(Strength::XXSoft.of(colors.text)).text_color(colors.text))
                    })
                    .when(pointed == Some(i + 1), |v| v.bg(Strength::XXSoft.of(colors.text)).text_color(colors.text))
                    .when(selected, |v| v.bg(colors.brand).text_color(colors.on_main).emphasis())
                    .child((i + 1).to_string())
            }),
        );
        h_flex()
            .min_w_0()
            .corners(Corner::Control)
            .bg(colors.raised)
            .when(!self.available.is_empty(), |v| v.pl(room).child(track))
            .child(button)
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
