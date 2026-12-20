use super::contrast::{Contrast, least_reaching};
use super::oklab::Oklab;
use super::srgb::Srgb;

/// Stops at even steps of Oklab's lightness, all at one chroma on one hue, so each step looks as far from the next as
/// any other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Ramp {
    pub(super) tint: Srgb,
    pub(super) chroma: Chroma,
    pub(super) darkest: Lightness,
    pub(super) lightest: Lightness,
    /// The darkest and the lightest among them, so at least two.
    pub(super) stops: u8,
}

/// Counted up from its darkest, which is 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Stop(pub(super) u8);

#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub(super) struct Lightness(pub(super) f64);

#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub(super) struct Chroma(pub(super) f64);

impl Ramp {
    pub(super) fn grey(&self, stop: Stop) -> Srgb {
        debug_assert!(stop.0 < self.stops, "stop {} of a ramp of {}", stop.0, self.stops);
        let apart = (self.lightest.0 - self.darkest.0) / f64::from(self.stops.max(2) - 1);
        self.at(Lightness(self.darkest.0 + f64::from(stop.0) * apart))
    }

    /// The darkest of the ramp's hue and chroma whose contrast on `page` reaches `contrast`, past the lightest stop.
    pub(super) fn text(&self, contrast: Contrast, page: Srgb) -> Srgb {
        least_reaching(contrast, page, (Oklab::from(page).l, 1.0), |lightness| self.at(Lightness(lightness)))
    }

    /// Whether or not a stop is there.
    fn at(&self, lightness: Lightness) -> Srgb {
        let hue = Oklab::from(self.tint).hue();
        Oklab { l: lightness.0, a: self.chroma.0 * hue.cos(), b: self.chroma.0 * hue.sin() }.srgb()
    }
}
