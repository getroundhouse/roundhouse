use gpui_kit::{App, BoxShadow, Div, Pixels, Styled as _, div, point, px};

use crate::colors::{Colors, colors};
use crate::shape::{Corner, EDGE, Shaped as _};

const SHADOW: [Layer; 2] = [
    Layer { below: px(8.0), blur: px(12.0), strength: 0.225 },
    Layer { below: px(2.0), blur: px(3.0), strength: 0.15 },
];

/// Its blur is as GPUI measures one.
struct Layer {
    below: Pixels,
    blur: Pixels,
    strength: f32,
}

/// What opens over the rest and is neither a card nor a menu, such as the find bar, with its fill, edge, corners and
/// shadow. Whoever fills it says how wide it is and how much room its content has.
pub fn over(cx: &App) -> Div {
    let colors = colors(cx);
    div()
        .corners(Corner::Card)
        .border(EDGE)
        .border_color(colors.edge)
        .bg(colors.over)
        .text_color(colors.text)
        .shadow(shadow(colors))
}

#[expect(
    clippy::disallowed_methods,
    reason = "the shadow's layers, each as strong as the design's shadow token has it"
)]
pub(crate) fn shadow(colors: &Colors) -> Vec<BoxShadow> {
    let layer = |layer: &Layer| BoxShadow {
        color: colors.shadow.opacity(layer.strength),
        offset: point(px(0.0), layer.below),
        blur_radius: layer.blur,
        spread_radius: px(0.0),
        inset: false,
    };
    SHADOW.iter().map(layer).collect()
}
