use gpui_kit::{App, Pixels, ScaledPixels, SharedString, Styled, TextRun, Window, font, px};

use crate::typography::Type;

/// Each kind of text a line can mix, placed on body text's baseline, since a row centres what's in it, so smaller text,
/// or a font that reaches less far up, would sit higher than body text beside it. Every line is spaced as body text is,
/// so each line's box is as tall as the others.
#[derive(Clone, Debug)]
pub struct LineText {
    pub body: Placed,
    pub detail: Placed,
    pub code: Placed,
}

impl LineText {
    pub fn new(window: &Window, cx: &App) -> Self {
        let rem = window.rem_size();
        let body_size = Type::Body.size(rem);
        // Rounded to whole device pixels, as GPUI rounds a line's height before it lays the line out and draws it.
        let line_height = window.pixel_snap(Type::Body.default_lines());
        let body = Placing { line_height, below_middle: below_middle(&Type::Body.family(cx), body_size, window) };
        let place = |kind: Type| body.place(kind.family(cx), kind.size(rem), window);
        Self { body: place(Type::Body), detail: place(Type::Detail), code: place(Type::Code) }
    }
}

#[derive(Clone, Debug)]
pub struct Placed {
    family: SharedString,
    size: Pixels,
    line_height: Pixels,
    shift: Pixels,
}

impl Placed {
    /// Its weight is left to it, since a family's weights reach as far above and below the baseline as each other.
    pub fn set<E: Styled>(&self, element: E) -> E {
        element.font_family(self.family.clone()).text_size(self.size).line_height(self.line_height).top(self.shift)
    }
}

#[derive(Clone, Copy)]
struct Placing {
    line_height: Pixels,
    below_middle: Pixels,
}

impl Placing {
    fn place(self, family: SharedString, size: Pixels, window: &Window) -> Placed {
        // GPUI rounds the move to whole device pixels, and then each glyph's baseline, so the two roundings could leave
        // the baselines a pixel apart. So the move comes from the pixel each baseline lands on.
        let scale = window.scale_factor();
        let lands = |below_middle: Pixels| nearest_pixel((self.line_height / 2.0 + below_middle).scale(scale));
        let shift = lands(self.below_middle) - lands(below_middle(&family, size, window));
        Placed { family, size, line_height: self.line_height, shift: px(shift.0 / scale) }
    }
}

/// Read from a line laid out in the font, as the text system lays out the line it draws, rather than from the font's
/// own figures, which a platform's text system can add to.
pub(crate) fn below_middle(family: &SharedString, size: Pixels, window: &Window) -> Pixels {
    const SAMPLE: &str = "Hg";
    let run = TextRun { len: SAMPLE.len(), font: font(family.clone()), ..TextRun::default() };
    let line = window.text_system().layout_line(SAMPLE, size, &[run], None);
    (line.ascent - line.descent) / 2.0
}

/// The one above at a tie, as GPUI places a glyph.
pub(crate) fn nearest_pixel(at: ScaledPixels) -> ScaledPixels {
    ScaledPixels((at.0 - 0.5).ceil())
}
