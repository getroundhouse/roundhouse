use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{Anchor, Div, ParentElement as _, Styled as _};
use look::{ButtonKind, ControlSize, Corner, Shaped as _, Side, Space, Strength, Typeset as _};

use super::choices::View;
use super::window::ModelLayout as Layout;

impl Layout {
    fn previews_turn(self) -> bool {
        matches!(
            self,
            Self::Strong
                | Self::Fast
                | Self::Both
                | Self::LongDraftBoth
                | Self::QuickOnce
                | Self::SteeringOnce
                | Self::Queued(_)
                | Self::MenuFast
                | Self::MenuStrong
                | Self::SendMenu
        )
    }

    pub(super) fn send_open(self) -> bool {
        matches!(self, Self::OpenSend | Self::MenuNormal | Self::MenuFast | Self::MenuStrong | Self::SendMenu)
    }
}

impl View<'_> {
    pub(super) fn selection(&self, layout: Layout, chat: bool) -> Div {
        let c = look::colors(self.cx);
        let room = (ControlSize::Regular.height(self.window) - ControlSize::Small.height(self.window)) / 2.0;
        h_flex()
            .min_w_0()
            .corners(Corner::Control)
            .bg(c.raised)
            .pl(room)
            .child(self.level_strip(layout))
            .child(self.trigger(layout, chat))
    }

    fn trigger(&self, layout: Layout, chat: bool) -> Div {
        let c = look::colors(self.cx);
        let choice = Self::selected(layout);
        let button = look::button("model", ButtonKind::Borderless, ControlSize::Regular, choice.model)
            .after(self.details(layout))
            .on(layout.picker_open())
            .tooltip(if chat { "Choose a model for this chat" } else { "Choose a model for this workspace" });
        let trigger = h_flex()
            .flex_none()
            .corners(Corner::Control)
            .when(matches!(layout, Layout::PointModel | Layout::OverOpus), |v| v.bg(Strength::XXSoft.of(c.text)));
        if layout.previews_turn() || layout == Layout::QueuePreview {
            let badge = if layout == Layout::QueuePreview {
                self.badge("Queue").bg(Strength::Soft.of(c.text)).text_color(c.text)
            } else {
                self.once_badge()
            };
            trigger.pr(Space::XSmall).child(button.after(badge).stands_out(&[Side::Right]))
        } else {
            trigger.child(button.menu(Anchor::BottomLeft, |menu, _, _| menu))
        }
    }

    fn once_badge(&self) -> Div {
        let c = look::colors(self.cx);
        self.badge("Once").bg(Strength::Soft.of(c.brand)).text_color(c.current)
    }

    fn badge(&self, label: &'static str) -> Div {
        self.detail(label).emphasis().px(Space::XSmall).corners(Corner::InlineControl)
    }

    fn details(&self, layout: Layout) -> Div {
        let c = look::colors(self.cx);
        let choice = Self::selected(layout);
        let speed = Self::tier(layout);
        h_flex()
            .gap(Space::XSmall)
            .child(self.detail(choice.effort))
            .when(speed != "Standard", |v| v.child(self.detail("·")).child(self.detail(speed).text_color(c.text)))
    }
}
