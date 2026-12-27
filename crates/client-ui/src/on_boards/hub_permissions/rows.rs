use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, div};
use look::{Button, ButtonKind, ControlSize, IconSize, IconSizing as _, Space, Type, Typeset as _};

use super::super::setting::setting;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Standing {
    Allowed,
    Off,
    /// macOS has no way to ask.
    Unsaid,
}

#[derive(Clone, Copy)]
pub(super) struct Row {
    pub(super) name: &'static str,
    pub(super) does: &'static str,
    pub(super) standing: Standing,
    /// Where to go in System Settings, and which app to turn on.
    pub(super) listed: Option<&'static str>,
    pub(super) fix: Option<&'static str>,
}

impl Row {
    pub(super) fn draw(self, window: &Window, cx: &App) -> Div {
        let fixed = self.standing == Standing::Allowed;
        let control = h_flex()
            .gap(Space::Large)
            .children(said(self.standing, window, cx))
            .children(self.fix.filter(|_| !fixed).map(|words| button(self.name, words)));
        let listed = self.listed.filter(|_| !fixed);
        setting(self.name, self.does, control, window, cx).children(
            listed
                .map(|words| div().text_color(look::colors(cx).text_muted).typeset(Type::Detail, window).child(words)),
        )
    }
}

fn button(id: &'static str, words: &'static str) -> Button {
    look::button(id, ButtonKind::Outlined, ControlSize::Regular, words)
}

fn said(standing: Standing, window: &Window, cx: &App) -> Option<Div> {
    let colors = look::colors(cx);
    let (icon, words, color) = match standing {
        Standing::Allowed => (Lucide::Check, "Allowed", colors.text_muted),
        Standing::Off => (Lucide::TriangleAlert, "Off", colors.warning),
        Standing::Unsaid => return None,
    };
    let icon = Icon::new(icon).sized(IconSize::Regular, window);
    Some(h_flex().flex_none().gap(Space::Small).text_color(color).child(icon).child(words))
}
