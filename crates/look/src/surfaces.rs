use gpui_kit::{App, BoxShadow, Global, Hsla, point, px};

use crate::{Colors, Strength, controls};

/// Opaque even on a tinted card. Only the fine line round the action takes some of what's under it.
pub struct Surfaces {
    pub(crate) panel: Hsla,
    pub(crate) panel_edge: Hsla,
    /// Around a status on the inset fill.
    pub status_edge: Hsla,
    pub(crate) sidebar_status_edge: Hsla,
    pub prompt: Hsla,
    pub(crate) checked: Hsla,
    pub(crate) field_focus: Hsla,
    pub(crate) main: Hsla,
    pub(crate) main_hover: Hsla,
    pub(crate) main_pressed: Hsla,
    pub(crate) on_main: Hsla,
    pub(crate) main_edge: Hsla,
    pub(crate) on_light: Hsla,
}

impl From<&Colors> for Surfaces {
    fn from(c: &Colors) -> Self {
        let panel = c.raised.blend(Strength::XStrong.of(c.inset));
        let panel_edge = |fill: Hsla| fill.blend(Strength::XStrong.of(c.edge));
        let main = c.inset.blend(Strength::Strong.of(c.brand));
        let (main_hover, main_pressed) = controls::filled_states(main, c);
        Self {
            panel,
            panel_edge: panel_edge(panel),
            status_edge: panel_edge(c.inset),
            sidebar_status_edge: panel_edge(c.sidebar_status),
            prompt: c.pane.blend(Strength::XSoft.of(c.brand)),
            field_focus: c.control_edge.blend(Strength::Strong.of(c.brand)),
            main,
            main_hover,
            main_pressed,
            // Hover is the lightest fill. Keep the label and the fainter line steady through a press.
            on_main: c.copper_on(main_hover, 70.0),
            main_edge: Strength::Medium.of(c.copper_on(main_hover, 60.0)),
            on_light: c.inset,
            checked: c.text_muted,
        }
    }
}

impl Global for Surfaces {}

pub fn surfaces(cx: &App) -> &Surfaces {
    cx.global::<Surfaces>()
}

/// A line inside the existing shape, so words and square icons keep the same room.
pub(crate) fn line(color: Hsla) -> BoxShadow {
    BoxShadow { color, offset: point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: crate::EDGE, inset: true }
}
