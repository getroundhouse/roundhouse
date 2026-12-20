use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::{App, ElementId, Pixels, Styled as _, div, px};

use crate::copy::SHOWN;
use crate::{Button, ButtonKind, ControlSize, Corner, Shaped as _, colors, glyph_button, icon_button};

/// As wide as the square in Stop's icon at the size Copy's icon is, so the two weigh the same.
const STOP_SQUARE: Pixels = px(10.0);

/// Drawn as Copy is, to sit beside it, in [`crate::in_the_cutout`]: a speaker while it's still, and Stop, filled and
/// lit as a button that's on, while it reads.
#[expect(clippy::disallowed_methods, reason = "faded as much as Copy's icon is, which it sits beside")]
pub fn read_aloud_button(id: impl Into<ElementId>, reading: bool, cx: &App) -> Button {
    let shown = colors(cx).text.opacity(SHOWN);
    let (button, label) = if reading {
        let stop = div().size(STOP_SQUARE).corners(Corner::Glyph).bg(shown);
        (glyph_button(id, ButtonKind::Borderless, ControlSize::Small, stop), "Stop reading")
    } else {
        let speaker = Icon::new(IconName::Volume2).text_color(shown);
        (icon_button(id, ButtonKind::Borderless, ControlSize::Small, speaker), "Read aloud")
    };
    button.on(reading).accessibility_label(label).tooltip(label)
}
