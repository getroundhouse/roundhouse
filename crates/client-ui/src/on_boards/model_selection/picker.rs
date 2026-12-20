use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::input::InputState;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, AppContext as _, Div, IntoElement, ParentElement as _, RenderOnce, Styled as _, Window, px};
use look::{ButtonKind, ControlSize, KeyKind, Lined as _, RowSize, Space, SwitchKind};

use super::catalog::CatalogStudy;
use super::choices::{View, action, grow, small};
use super::names::LevelStudy;
use super::window::ModelLayout as Layout;
use crate::model_selection::Picker;

#[derive(IntoElement)]
pub(super) struct Query {
    pub(super) text: &'static str,
    pub(super) hint: &'static str,
}

impl RenderOnce for Query {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(self.hint).default_value(self.text));
        let field = look::field("query", &input, look::FieldKind::Boxed, ControlSize::Regular)
            .icon(gpui_kit::component::IconName::Search);
        if self.text.is_empty() {
            field.after(look::key(KeyKind::Capped, "secondary-j"))
        } else {
            field.after(action("clear", Glyph::Close).tooltip("Clear search"))
        }
    }
}

impl Layout {
    pub(super) fn narrow_picker(self) -> bool {
        matches!(self, Self::Compact | Self::Levels(LevelStudy::Compact))
            || matches!(self, Self::Catalog(study) if study.narrow())
    }

    fn scale_open(self) -> bool {
        matches!(
            self,
            Self::Picker | Self::Levels(_) | Self::BrowseSix | Self::Compact | Self::OpenOpus | Self::Alternative
        )
    }

    pub(super) fn picker_open(self) -> bool {
        self.scale_open() || matches!(self, Self::Catalog(_))
    }
}

pub(super) fn segments(values: &[&'static str], selected: &str) -> look::Switch {
    let mut control = look::switch(SwitchKind::Tracked);
    for &name in values {
        control = control.words(name, name, selected == name, |_, _| {});
    }
    control
}

impl View<'_> {
    pub(super) fn picker_width(&self) -> f32 {
        if self.narrow_picker { 448.0 } else { Picker::WIDTH }
    }

    pub(super) fn picker(&self, layout: Layout, chat: bool) -> Div {
        let (text, body) = if let Layout::Levels(study) = layout {
            ("", self.names(study))
        } else if let Layout::Catalog(study) = layout {
            (study.query(), self.catalog(study))
        } else {
            ("", self.split_scale(layout))
        };
        let hint =
            if self.narrow_picker { "Search models, agents, efforts" } else { "Search models, agents and efforts" };
        let mode = if layout.scale_open() { "Levels" } else { "Models" };
        let header = h_flex()
            .gap(Space::Small)
            .child(grow().child(Query { text, hint }))
            .child(segments(&["Levels", "Models"], mode));
        look::over(self.cx).w(px(self.picker_width())).p(Space::Medium).child(
            v_flex()
                .relative()
                .gap(Space::Small)
                .child(header)
                .child(body.h(Picker::body_height(if layout.five_levels() { 5 } else { 7 }, self.window)))
                .child(self.apply(layout, chat))
                .when(layout == Layout::Catalog(CatalogStudy::Agents), |v| v.child(self.agent_filter())),
        )
    }

    fn apply(&self, layout: Layout, chat: bool) -> Div {
        let title = if chat { "Use in chat" } else { "Use in workspace" };
        let footer = h_flex()
            .gap(Space::Medium)
            .line_over(self.cx)
            .pt(Space::Small)
            .child(small("manage", "Manage models…").icon(Glyph::Settings))
            .child(grow())
            .min_h(RowSize::Regular.height(self.window) + look::EDGE);
        if layout.scale_open() {
            return footer.child(self.shortcut("enter", title));
        }
        let button = look::button("apply", ButtonKind::Main, ControlSize::Regular, title)
            .after(look::key(KeyKind::Plain, "enter"));
        let Layout::Catalog(study) = layout else {
            return footer.child(button);
        };
        if study.empty() {
            return footer.child(self.shortcut("escape", "Clear search"));
        }
        if study.speed() != "Standard" {
            return footer
                .when(!self.narrow_picker, |r| r.child(self.detail("May use more of your allowance.")))
                .child(button);
        }
        footer
            .when(!self.narrow_picker, |r| r.child(self.shortcut("tab", "Effort")))
            .when(!study.query().is_empty(), |r| r.child(self.shortcut("escape", "Clear")))
            .child(button)
    }
}
