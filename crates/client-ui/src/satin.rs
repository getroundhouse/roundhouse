//! A still highlight across an icon or a short label.

use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, App, Bounds, ContentMask, Hsla, IntoElement, Styled as _, StyledText, TransformationMatrix, Window,
    canvas, point, px,
};
use look::{IconSize, Strength};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Finish {
    Copper,
    SoftAmber,
    Green,
}

impl Finish {
    fn base(self, colors: &look::Colors) -> Hsla {
        match self {
            Self::Copper => colors.brand,
            Self::SoftAmber => colors.needs_you.blend(Strength::XStrong.of(colors.text_muted)),
            Self::Green => colors.done,
        }
    }
}

pub(crate) fn icon(name: IconName, size: IconSize, finish: Finish, window: &Window) -> AnyElement {
    icon_toned(name, size, finish, window, |_, lit| lit)
}

pub(crate) fn icon_toned(
    name: IconName,
    size: IconSize,
    finish: Finish,
    window: &Window,
    tone: impl Fn(Hsla, Hsla) -> Hsla + 'static,
) -> AnyElement {
    let path = name.path();
    canvas(
        |_, _, _| {},
        move |bounds, (), window, cx| {
            let colors = look::colors(cx);
            let base = finish.base(colors);
            let scale = window.scale_factor();
            let left = (bounds.left() * scale).round();
            let right = (bounds.right() * scale).round();
            // Clip at device pixel boundaries so adjacent slices of the same SVG never overlap.
            let mut x = left;
            while x < right {
                let along = (x - left + px(0.5)) / (right - left);
                let color = tone(base, satin(colors, base, along));
                let slice =
                    Bounds::from_corners(point(x / scale, bounds.top()), point((x + px(1.0)) / scale, bounds.bottom()));
                window.with_content_mask(Some(ContentMask { bounds: slice }), |window| {
                    let _ = window.paint_svg(bounds, path.clone(), None, TransformationMatrix::unit(), color, cx);
                });
                x += px(1.0);
            }
        },
    )
    .size(size.size(window))
    .flex_none()
    .into_any_element()
}

// Sample the finish once per letter so the label stays a single run of readable text.
pub(crate) fn label(words: &'static str, finish: Finish, cx: &App) -> StyledText {
    let colors = look::colors(cx);
    let base = finish.base(colors);
    let width = words.chars().map(|_| 1f32).sum::<f32>();
    let mut center = 0.5;
    StyledText::new(words).with_highlights(words.char_indices().map(|(start, ch)| {
        let ink = satin(colors, base, center / width);
        center += 1.0;
        (start..start + ch.len_utf8(), ink.into())
    }))
}

// A broad highlight just left of centre, with shade on either side.
fn satin(colors: &look::Colors, base: Hsla, along: f32) -> Hsla {
    let band = |center: f32, width: f32| (1.0 - ((along - center) / width).abs()).max(0.0);
    let shade = band(0.76, 0.25) + band(0.0, 0.23);
    base.blend(Strength::Medium.of_fading(colors.pane, shade))
        .blend(Strength::XStrong.of_fading(colors.main, band(0.42, 0.34)))
}

#[cfg(test)]
mod tests {
    use super::{Finish, satin};

    #[test]
    fn copper_soft_amber_and_green_have_the_same_highlight_and_shaded_edges() {
        let colors = look::Colors::dark();
        for finish in [Finish::Copper, Finish::SoftAmber, Finish::Green] {
            let base = finish.base(&colors);
            let light = |along| satin(&colors, base, along).l;
            assert!(light(0.05) < base.l && light(0.8) < base.l);
            assert!(light(0.25) > base.l && light(0.6) > base.l);
            assert!(light(0.4) > light(0.25) && light(0.4) > light(0.6));
        }
    }
}
