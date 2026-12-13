use gpui_kit::{Hsla, hsla};

use super::Strength;
use super::contrast::{Contrast, least_reaching};
use super::palette::MUTED;
use super::srgb::Srgb;

/// Text, translucent fill and edge in a colour supplied from outside the app.
#[derive(Clone, Copy, Debug)]
pub struct Tint {
    pub text: Hsla,
    pub fill: Hsla,
    pub edge: Hsla,
}

impl Tint {
    pub fn on(color: Hsla, surface: Hsla) -> Self {
        let base = hsla(color.h, color.s.min(0.75), color.l.clamp(0.72, 0.82), 1.0);
        let fill = Strength::Soft.of(base);
        let background = Srgb::from(surface.blend(fill));
        let ink = Srgb::from(base);
        // Blues and purples can still fall below the contrast for reading at the same HSL lightness as yellow.
        let text = if Contrast::of(ink, background) < MUTED {
            let white = Srgb::from_hex(0xff_ffff);
            least_reaching(MUTED, background, (0.0, 1.0), |share| white.over(ink, share)).into()
        } else {
            base
        };
        Self { text, fill, edge: Strength::Strong.of(base) }
    }
}
