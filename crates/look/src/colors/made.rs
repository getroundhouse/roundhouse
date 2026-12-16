use gpui_kit::Hsla;

use super::contrast::{Contrast, least_reaching};
use super::oklab::Oklab;
use super::palette::hsla;
use super::ramp::{Ramp, Stop};
use super::srgb::Srgb;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Made {
    Grey(Stop),
    Text(Contrast),
    /// Over the page, at a strength from 0 to 1.
    Wash(f64),
    /// The least of the way toward the text that reaches a contrast on the page, so it keeps as much of the brand as it
    /// can.
    Tint(Contrast),
    /// As `0xrrggbbaa`.
    Fixed(u32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Recipe {
    pub(super) greys: Ramp,
    /// The stop that text's contrast is measured on, and that a wash is over.
    pub(super) page: Stop,
    pub(super) brand: Srgb,
    /// Text's contrast on the page, which a tint pales toward.
    pub(super) text: Contrast,
}

/// A fixed colour can be given as its `0xrrggbbaa`, or as an [`Srgb`].
pub(super) fn color(made: impl Into<Made>, recipe: &Recipe) -> Hsla {
    let page = recipe.greys.grey(recipe.page);
    match made.into() {
        Made::Grey(stop) => recipe.greys.grey(stop).into(),
        Made::Text(contrast) => recipe.greys.text(contrast, page).into(),
        Made::Wash(strength) => recipe.brand.over(page, strength).into(),
        Made::Tint(contrast) => recipe.tint(contrast).into(),
        Made::Fixed(rgba) => hsla(rgba),
    }
}

impl Recipe {
    pub(super) fn tint(&self, contrast: Contrast) -> Srgb {
        let page = self.greys.grey(self.page);
        tint_on(self.brand, self.greys.text(self.text, page), contrast, page)
    }
}

fn tint_on(brand: Srgb, text: Srgb, contrast: Contrast, fill: Srgb) -> Srgb {
    let (brand, text) = (Oklab::from(brand), Oklab::from(text));
    least_reaching(contrast, fill, (0.0, 1.0), |share| brand.toward(text, share).srgb())
}

impl super::Colors {
    /// Keep as much copper as the contrast against this fill allows.
    pub(crate) fn copper_on(&self, fill: Hsla, minimum_lc: f64) -> Hsla {
        tint_on(self.brand.into(), self.text.into(), Contrast(minimum_lc), fill.into()).into()
    }
}

impl From<u32> for Made {
    fn from(rgba: u32) -> Self {
        Made::Fixed(rgba)
    }
}

impl From<Srgb> for Made {
    fn from(color: Srgb) -> Self {
        Made::Fixed(color.rgba())
    }
}
