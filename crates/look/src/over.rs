use gpui_kit::{App, BoxShadow, Div, IntoElement, ParentElement as _, Pixels, Styled as _, div, point, px};

use crate::Strength;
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

/// A pane sliding to the right, raised above what's revealed on its left. The edge sits
/// over the content so the transcript keeps its full width throughout the gesture.
#[expect(clippy::disallowed_methods, reason = "fade from the pane to its raised fill as it slides aside")]
pub fn sliding_panel(content: impl IntoElement, radius: Pixels, depth: f32, cx: &App) -> Div {
    let colors = colors(cx);
    if depth == 0.0 {
        return div().bg(colors.pane).child(content);
    }
    let raised = colors.over.blend(Strength::XStrong.of(colors.raised));
    let layers = SHADOW.iter().map(|layer| BoxShadow {
        color: Strength::XStrong.of_fading(colors.shadow, depth),
        offset: point(layer.blur * -0.55, px(2.0)),
        blur_radius: layer.blur * 1.5,
        spread_radius: px(0.0),
        inset: false,
    });
    let edge = div()
        .absolute()
        .inset_0()
        .rounded(radius)
        .border(EDGE)
        .border_color(Strength::Medium.of_fading(colors.text, depth));
    div()
        .rounded(radius)
        .bg(colors.pane.blend(raised.opacity(depth)))
        .shadow(layers.collect())
        .child(content)
        .child(edge)
}
