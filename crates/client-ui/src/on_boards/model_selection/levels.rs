use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{Div, ParentElement as _, Styled as _};
use look::{ControlSize, Corner, KeyKind, Shaped as _, Space, Strength, Type, Typeset as _};

use super::choices::{View, action, grow, small};
use super::window::ModelLayout as Layout;

impl Layout {
    pub(super) fn five_levels(self) -> bool {
        matches!(
            self,
            Self::Starter | Self::Five | Self::FiveApplied | Self::SteeringOnce | Self::Queued(_) | Self::QueuePreview
        )
    }
}

impl View<'_> {
    pub(super) fn level_strip(&self, layout: Layout) -> Div {
        let c = look::colors(self.cx);
        let count = if layout == Layout::Three {
            3
        } else if layout.five_levels() {
            5
        } else {
            7
        };
        let chosen = Self::selected(layout).level;
        let size = ControlSize::Small.height(self.window);
        h_flex().min_w_0().gap(look::EDGE).corners(Corner::Control).bg(c.pane).children((1..=count).map(|n| {
            let selected = chosen == Some(n);
            h_flex()
                .size(size)
                .min_w(Space::Large)
                .justify_center()
                .corners(Corner::Control)
                .typeset(Type::Detail, self.window)
                .text_color(c.text_muted)
                .when(layout == Layout::PointLevel && n == 7, |d| d.bg(Strength::XXSoft.of(c.text)).text_color(c.text))
                .when(selected, |d| d.bg(c.brand).text_color(c.on_main).emphasis())
                .child(n.to_string())
        }))
    }

    pub(super) fn starter(&self) -> Div {
        let c = look::colors(self.cx);
        h_flex()
            .px(Space::Medium)
            .py(Space::Small)
            .bg(c.pane)
            .corners(Corner::Control)
            .gap(Space::Medium)
            .child(self.icon(Glyph::Settings2).text_color(c.current))
            .child(
                v_flex()
                    .gap(Space::XSmall)
                    .child(self.label("Your usual model is at 4"))
                    .child(self.detail("Choose a lower number for a quick edit or 5 for a harder task.")),
            )
            .child(grow())
            .child(small("setup", "Customize…"))
            .child(action("close", Glyph::Close))
    }

    pub(super) fn shortcut(&self, code: &'static str, name: &'static str) -> Div {
        h_flex().gap(Space::Small).child(look::key(KeyKind::Capped, code)).child(self.detail(name))
    }
}
