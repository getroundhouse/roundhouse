use gpui_kit::Hsla;

use crate::{Colors, Strength, controls};

/// Opaque even on a tinted card. Only the fine line round the action takes some of what's under it.
pub struct Surfaces {
    pub(super) panel: Hsla,
    pub prompt: Hsla,
    pub(super) checked: Hsla,
    pub(super) field_focus: Hsla,
    pub(super) main: Hsla,
    pub(super) main_hover: Hsla,
    pub(super) main_pressed: Hsla,
    pub(super) on_main: Hsla,
    pub(super) main_edge: Hsla,
    pub(super) on_light: Hsla,
}

impl From<&Colors> for Surfaces {
    fn from(c: &Colors) -> Self {
        let main = c.inset.blend(Strength::Strong.of(c.brand));
        let (main_hover, main_pressed) = controls::filled_states(main, c);
        Self {
            panel: c.raised.blend(Strength::XStrong.of(c.inset)),
            prompt: c.pane.blend(Strength::XSoft.of(c.brand)),
            field_focus: c.control_edge.blend(Strength::XXStrong.of(c.brand)),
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
