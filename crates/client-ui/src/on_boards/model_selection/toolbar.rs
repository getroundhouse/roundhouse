use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{Div, ParentElement as _, Styled as _};
use look::{Corner, Shaped as _, Side, Space, Strength, Typeset as _};

use super::choices::{Choice, View};
use super::window::ModelLayout as Layout;
use crate::model_selection::{Control, EmptyControl, SelectionLabel, Target};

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

impl Choice {
    pub(super) fn label(self, speed: Option<&str>) -> SelectionLabel {
        SelectionLabel {
            number: self.level,
            model: self.model.to_owned(),
            effort: Some(self.effort.to_owned()),
            speed: speed.map(str::to_owned),
        }
    }
}

impl View<'_> {
    pub(super) fn selection(&self, layout: Layout, chat: bool) -> Div {
        let c = look::colors(self.cx);
        let count = if layout == Layout::Three {
            3
        } else if layout.five_levels() {
            5
        } else {
            7
        };
        let speed = Self::tier(layout);
        let choice = Self::selected(layout);
        let control = Control {
            target: if chat { Target::Chat } else { Target::Workspace },
            label: Some(choice.label((speed != "Standard").then_some(speed))),
            available: vec![true; count],
            open: layout.picker_open(),
            preview: matches!(layout, Layout::PointLevel | Layout::PointUnranked),
            empty: EmptyControl::Choose,
        };
        let button = control.button(self.window, self.cx);
        let trigger = h_flex()
            .flex_none()
            .corners(Corner::Control)
            .when(matches!(layout, Layout::PointModel | Layout::OverOpus), |v| v.bg(Strength::XXSoft.of(c.text)));
        let trigger = if layout.previews_turn() || layout == Layout::QueuePreview {
            let badge = if layout == Layout::QueuePreview {
                self.badge("Queue").bg(Strength::Soft.of(c.text)).text_color(c.text)
            } else {
                self.once_badge()
            };
            trigger.pr(Space::XSmall).child(button.after(badge).stands_out(&[Side::Right]))
        } else {
            trigger.child(button.with_caret())
        };
        control.row(self.window, self.cx, (layout == Layout::PointLevel).then_some(7), |_, _, _| {}, trigger)
    }

    fn once_badge(&self) -> Div {
        let c = look::colors(self.cx);
        self.badge("Once").bg(Strength::Soft.of(c.brand)).text_color(c.current)
    }

    fn badge(&self, label: &'static str) -> Div {
        self.detail(label).emphasis().px(Space::XSmall).corners(Corner::InlineControl)
    }
}
