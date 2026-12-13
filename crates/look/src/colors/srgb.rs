use gpui_kit::Hsla;

use super::palette::hsla;

/// Every colour the palette makes ends as one, so each is exactly a colour the kit can draw, and can be written in hex.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Srgb(pub(super) [u8; 3]);

impl Srgb {
    pub(super) const fn from_hex(hex: u32) -> Self {
        let [_, red, green, blue] = hex.to_be_bytes();
        Self([red, green, blue])
    }

    pub(super) fn rgba(self) -> u32 {
        let [red, green, blue] = self.0;
        u32::from_be_bytes([red, green, blue, 0xff])
    }

    /// Mixed a byte at a time, as paint over the screen would be.
    pub(super) fn over(self, under: Srgb, strength: f64) -> Srgb {
        let mix = |over: u8, under: u8| {
            let (over, under) = (f64::from(over), f64::from(under));
            byte(under + strength * (over - under))
        };
        let ([r, g, b], [ur, ug, ub]) = (self.0, under.0);
        Srgb([mix(r, ur), mix(g, ug), mix(b, ub)])
    }
}

impl From<Hsla> for Srgb {
    fn from(color: Hsla) -> Self {
        let rgb = color.to_rgb();
        Self([rgb.r, rgb.g, rgb.b].map(|channel| byte(f64::from(channel) * 255.0)))
    }
}

impl From<Srgb> for Hsla {
    fn from(color: Srgb) -> Self {
        hsla(color.rgba())
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "rounded and held between 0 and 255 first, so it's a byte"
)]
pub(super) fn byte(value: f64) -> u8 {
    value.round().clamp(0.0, 255.0) as u8
}
