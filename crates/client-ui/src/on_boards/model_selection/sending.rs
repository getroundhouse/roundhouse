use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{Div, ParentElement as _, Styled as _, px};
use look::{ButtonKind, CardKind, CardWidth, ControlSize, KeyKind, Lined as _, RowSize, Space};

use super::choices::{OTHER, View, grow, small};
use super::window::ModelLayout as Layout;

const ACTIONS: [(&str, Layout, &str); 4] = [
    ("Normally", Layout::MenuNormal, "enter"),
    ("Highest level", Layout::MenuStrong, "ctrl-enter"),
    ("Fastest speed", Layout::MenuFast, "alt-enter"),
    ("Both", Layout::SendMenu, "ctrl-alt-enter"),
];

impl View<'_> {
    pub(super) fn send(&self, layout: Layout, chat: bool) -> Div {
        let size = ControlSize::Regular;
        let choosing = layout.picker_open();
        let main = if matches!(layout, Layout::Queued(_) | Layout::SteeringOnce | Layout::QueuePreview) {
            look::stop_button("stop", size, self.cx)
        } else if chat {
            look::icon_button("send", ButtonKind::Main, size, Glyph::ArrowUp)
                .accessibility_label("Send")
                .off(choosing || layout == Layout::Missing)
        } else {
            // Keep the width of Create with its Return key while the picker takes that key.
            let create = look::button("create", ButtonKind::Main, size, "Create").width(px(88.0));
            if choosing { create.off(true) } else { create.after(look::key(KeyKind::Plain, "enter")) }
        };
        h_flex().flex_none().child(main.on(layout.send_open()))
    }

    fn send_hint(&self, chat: bool) -> look::Card {
        let action = if chat { "Send" } else { "Create workspace" };
        let rows = ACTIONS.into_iter().map(|(label, variant, binding)| {
            let words = if variant == Layout::MenuNormal { self.label(action) } else { self.detail(label) };
            h_flex().justify_between().child(words).child(look::key(KeyKind::Capped, binding))
        });
        let hint = if chat { "Right-click for send options" } else { "Right-click for options" };
        look::card(CardKind::Over, CardWidth::Content)
            .child(v_flex().w(px(174.0)).gap(Space::XSmall).children(rows))
            .child(self.detail(hint).line_over_on(CardKind::Over, self.cx).pt(Space::Small))
    }

    pub(super) fn send_popup(&self, layout: Layout, chat: bool) -> Option<Div> {
        if layout == Layout::SendHint {
            return Some(v_flex().child(self.send_hint(chat)));
        }
        if !layout.send_open() {
            return None;
        }
        let title = if chat { "Send this request" } else { "First request in this workspace" };
        let rows = ACTIONS.into_iter().enumerate().map(|(index, (label, variant, _))| {
            let selected = layout == variant;
            let choice = Self::selected(variant);
            look::list_row(("send-choice", index), RowSize::Regular)
                .chosen(selected)
                .child(gpui_kit::div().w(px(112.0)).child(label))
                .child(self.identity(choice, selected))
                .child(grow())
                .child(self.detail(Self::tier(variant)).when(selected, |v| v.text_color(look::colors(self.cx).text)))
        });
        let content = v_flex().child(self.detail(title).px(Space::Small).py(Space::Small)).children(rows);
        Some(look::over(self.cx).w(px(328.0)).p(look::ROWS_INSET).child(content))
    }

    pub(super) fn missing(&self) -> Div {
        v_flex()
            .gap(Space::Small)
            .p(Space::Small)
            .child(
                h_flex()
                    .gap(Space::Small)
                    .child(self.icon(Glyph::TriangleAlert).text_color(look::colors(self.cx).warning))
                    .child(self.label("Sol is at its limit until 4 pm.")),
            )
            .child(self.detail("Keep your draft and switch to the other model at 4."))
            .child(
                h_flex()
                    .gap(Space::Small)
                    .child(self.identity(OTHER, false))
                    .child(grow())
                    .child(small("all", "More choices…"))
                    .child(look::button("instead", ButtonKind::Edged, ControlSize::Small, "Use Opus High")),
            )
    }
}
