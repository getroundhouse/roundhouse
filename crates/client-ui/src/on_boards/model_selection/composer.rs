use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{Div, ParentElement as _, Styled as _, div, px};
use look::{ControlSize, Corner, Space, Type, Typeset as _};

use super::choices::{ACTIVE, AFTER_ONCE, BUILD, COPY, Choice, EDIT, HIGHEST, OTHER, SIX, START, USUAL, View};
use super::window::ModelLayout as Layout;

impl View<'_> {
    pub(super) fn footer(&self, layout: Layout, chat: bool) -> Div {
        let c = look::colors(self.cx);
        v_flex()
            .relative()
            .w_full()
            .bg(c.inset)
            .px(Space::Small)
            .py(Space::Medium)
            .gap(Space::Small)
            .when(!chat, |d| {
                d.border_x(look::EDGE)
                    .border_b(look::EDGE)
                    .border_color(c.control_edge)
                    .rounded_b(Corner::Card.radius())
            })
            .when(layout == Layout::Starter, |d| d.child(self.starter()))
            .when(layout == Layout::Missing, |d| d.child(self.missing()))
            .child(self.toolbar(layout, chat))
    }

    fn toolbar(&self, layout: Layout, chat: bool) -> Div {
        let size = ControlSize::Regular;
        let icon = |id, glyph| look::icon_button(id, look::ButtonKind::Quiet, size, glyph);
        h_flex()
            .w_full()
            .h(size.height(self.window))
            .gap(Space::XSmall)
            .child(icon("attach", Glyph::Plus))
            .child(h_flex().flex_1().min_w_0().child(self.selection(layout, chat)))
            .child(icon("mic", Glyph::Mic))
            .child(self.send(layout, chat))
    }

    pub(super) fn selected(layout: Layout) -> Choice {
        match layout {
            Layout::Catalog(study) => study.composer(),
            Layout::Levels(study) => study.current(),
            Layout::Starter => START,
            Layout::SteeringOnce | Layout::Queued(_) => ACTIVE,
            Layout::QueuePreview => AFTER_ONCE,
            Layout::Three => BUILD,
            Layout::QuickApplied | Layout::QuickOnce => EDIT,
            Layout::Long => SIX,
            Layout::Unranked | Layout::PointUnranked => COPY,
            Layout::Applied | Layout::FiveApplied | Layout::Alternative => OTHER,
            Layout::OverOpus
            | Layout::OpenOpus
            | Layout::Picked
            | Layout::Strong
            | Layout::Both
            | Layout::MenuStrong
            | Layout::SendMenu
            | Layout::LongDraftBoth => HIGHEST,
            Layout::Normal
            | Layout::Five
            | Layout::AtFast
            | Layout::AtUltra
            | Layout::PointLevel
            | Layout::PointModel
            | Layout::Picker
            | Layout::BrowseSix
            | Layout::Compact
            | Layout::SendIdle
            | Layout::SendHint
            | Layout::MenuNormal
            | Layout::OpenSend
            | Layout::Fast
            | Layout::MenuFast
            | Layout::LongDraft
            | Layout::FollowUp
            | Layout::Missing => USUAL,
        }
    }

    pub(super) fn tier(layout: Layout) -> &'static str {
        if matches!(layout, Layout::AtUltra | Layout::Fast | Layout::MenuFast) {
            "Ultra fast"
        } else if matches!(
            layout,
            Layout::AtFast
                | Layout::QuickApplied
                | Layout::QuickOnce
                | Layout::Both
                | Layout::SendMenu
                | Layout::LongDraftBoth
        ) {
            "Fast"
        } else {
            "Standard"
        }
    }

    pub(super) fn workspace_menu(&self, layout: Layout) -> Option<Div> {
        if layout.picker_open() {
            return Some(self.picker(layout, false));
        }
        self.send_popup(layout, false)
            .map(|content| h_flex().w(px(728.0)).justify_end().pr(Space::Small).child(content))
    }

    pub(super) fn chat(&self, layout: Layout, width: f32) -> Div {
        let c = look::colors(self.cx);
        let sending = layout.send_open() || matches!(layout, Layout::SendIdle | Layout::SendHint);
        let prompt = if sending {
            "Check for races."
        } else if matches!(layout, Layout::SteeringOnce | Layout::QueuePreview) {
            "Check the branch switch too."
        } else if matches!(layout, Layout::Queued(_)) {
            "Ask the agent to do something"
        } else if layout == Layout::FollowUp {
            "Apply the fix the reviewer suggested."
        } else if matches!(layout, Layout::LongDraft | Layout::LongDraftBoth) {
            "Check whether a delayed update could show the wrong PR. Start with the branch switch, then check what happens if the old response arrives after I switch back. Add a regression test for that sequence."
        } else {
            "Check whether a delayed update could show the wrong PR."
        };
        let draft = self
            .panel()
            .min_h(px(158.0))
            .overflow_hidden()
            .justify_between()
            .child(
                div()
                    .p(Space::Large)
                    .typeset(Type::Body, self.window)
                    .when(matches!(layout, Layout::Queued(_)), |v| v.text_color(c.text_faint))
                    .child(prompt),
            )
            .child(self.footer(layout, true))
            .border_color(c.control_edge);
        let body = v_flex().w(px(width)).children(self.queue(layout)).child(draft);
        let clear = ControlSize::Regular.height(self.window) + Space::Medium.size() + Space::Small.size();
        let popup = self.send_popup(layout, true).map(|v| v.absolute().right(Space::Small).bottom(clear));
        v_flex()
            .relative()
            .w(px(width))
            .gap(Space::XSmall)
            .when(sending, |v| v.pt(px(88.0)))
            .when(layout.picker_open(), |v| v.child(self.picker(layout, true)))
            .child(body)
            .children(popup)
    }
}
