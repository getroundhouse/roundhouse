//! How big an image is drawn in the room it's given, and which part of it shows.
//!
//! An image's size is counted in the screen's pixels rather than in points, so 100% is each of its pixels on one of
//! the screen's, which is the one size it's drawn at with nothing blended, whatever the screen's scale.

use gpui_kit::{Pixels, Point, Size, point, px, size};
use look::pixels;

use crate::picture::{PixelSize, fit};

/// How many of the screen's pixels each of the image's is drawn across.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub(crate) struct Ratio(pub(crate) f32);

impl Ratio {
    pub(crate) const ACTUAL: Ratio = Ratio(1.0);
    /// Past this, a pixel is a square big enough to count, and nothing more shows.
    const MOST: Ratio = Ratio(8.0);

    /// As `50%`, with a tenth where a whole number would say two zooms a key apart are the same, as `12.5%`.
    pub(crate) fn said(self) -> String {
        let percent = self.0 * 100.0;
        let said = if percent < 20.0 { format!("{percent:.1}") } else { format!("{percent:.0}") };
        format!("{}%", said.strip_suffix(".0").unwrap_or(&said))
    }

    pub(crate) fn is(self, other: Ratio) -> bool {
        (self.0 - other.0).abs() <= other.0 * NEARLY
    }
}

/// How far apart two ratios are, as a share of one, before they're drawn differently.
const NEARLY: f32 = 0.001;
/// How much of the next ratio a point of the wheel turns, so a notch of a mouse's wheel is about a tenth.
const WHEEL: f32 = 0.005;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Zoom {
    /// The whole image, as big as fits the room and no bigger than a point to each of its pixels, as the room's size
    /// changes.
    #[default]
    Fit,
    /// `middle` is the place in the image, in its pixels, that's in the middle of the room, unless that would show
    /// more than the margin past the image's edge.
    At { ratio: Ratio, middle: (f32, f32) },
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Step {
    In,
    Out,
}

/// An image in the room its host gives it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Laid {
    pub(crate) image: PixelSize,
    pub(crate) room: Size<Pixels>,
    /// The screen's pixels to a point.
    pub(crate) scale_factor: f32,
}

impl Laid {
    /// What's kept clear around the image, and how far past its edge it can be moved: the room an image fitted to
    /// the room has around it, and its edge.
    fn margin() -> Pixels {
        look::Space::XLarge.size() + look::EDGE
    }

    pub(crate) fn fit(&self) -> Ratio {
        let around = look::Space::XLarge.size() * 2.0;
        let room = size((self.room.width - around).max(px(0.0)), (self.room.height - around).max(px(0.0)));
        Ratio(fit(self.image, room) * self.scale_factor)
    }

    /// The smallest it's drawn: fitted, or at its own pixels where that's smaller, so that's always in reach.
    fn least(&self) -> Ratio {
        Ratio(self.fit().0.min(Ratio::ACTUAL.0))
    }

    pub(crate) fn ratio(&self, zoom: Zoom) -> Ratio {
        match zoom {
            Zoom::Fit => self.fit(),
            Zoom::At { ratio, .. } => ratio,
        }
    }

    /// Points to each of the image's pixels.
    pub(crate) fn scale(&self, zoom: Zoom) -> f32 {
        self.ratio(zoom).0 / self.scale_factor
    }

    /// Where the image's top left is, from the room's. Across or down, an image with room to spare is in the middle.
    pub(crate) fn origin(&self, zoom: Zoom) -> Point<Pixels> {
        let scale = self.scale(zoom);
        let middle = match zoom {
            Zoom::Fit => (pixels(self.image.width) / 2.0, pixels(self.image.height) / 2.0),
            Zoom::At { middle, .. } => middle,
        };
        let along = |side: u32, room: Pixels, middle: f32| {
            let (drawn, margin) = (px(pixels(side) * scale), Self::margin());
            // Half a point's leeway, so a fitted image, which has exactly the room, isn't moved by a rounding error.
            if drawn + margin * 2.0 <= room + px(0.5) {
                (room - drawn) / 2.0
            } else {
                (room / 2.0 - px(middle * scale)).clamp(room - margin - drawn, margin)
            }
        };
        point(along(self.image.width, self.room.width, middle.0), along(self.image.height, self.room.height, middle.1))
    }

    /// The zoom at `ratio`, or as near as an image is drawn, with what's `at` in the room staying there.
    pub(crate) fn about(&self, zoom: Zoom, at: Point<Pixels>, ratio: Ratio) -> Zoom {
        let (fit, least) = (self.fit(), self.least());
        let ratio = Ratio(ratio.0.clamp(least.0, Ratio::MOST.0.max(least.0)));
        if ratio.0 <= fit.0 && fit.is(least) {
            return Zoom::Fit;
        }
        let (origin, was, scale) = (self.origin(zoom), self.scale(zoom), ratio.0 / self.scale_factor);
        let middle = |at: Pixels, origin: Pixels, room: Pixels| {
            let in_image = f32::from(at - origin) / was;
            f32::from(room / 2.0 - at) / scale + in_image
        };
        let middle = (middle(at.x, origin.x, self.room.width), middle(at.y, origin.y, self.room.height));
        self.kept_in(ratio, middle)
    }

    /// The next of the zooms a key steps through: each doubling and halving of one image pixel to a screen pixel, and
    /// fitted.
    pub(crate) fn stepped(&self, zoom: Zoom, step: Step) -> Zoom {
        let (now, fit, least) = (self.ratio(zoom).0, self.fit(), self.least());
        let stops = (-16..=3).map(|power| Ratio(2_f32.powi(power))).chain([fit]);
        let stops = stops.filter(|stop| stop.0 >= least.0 * (1.0 - NEARLY) && stop.0 <= Ratio::MOST.0.max(least.0));
        let next = match step {
            Step::In => stops.filter(|stop| stop.0 > now * (1.0 + NEARLY)).min_by(|a, b| a.0.total_cmp(&b.0)),
            Step::Out => stops.filter(|stop| stop.0 < now * (1.0 - NEARLY)).max_by(|a, b| a.0.total_cmp(&b.0)),
        };
        match next {
            None => zoom,
            Some(next) if next.is(fit) => Zoom::Fit,
            Some(next) => self.about(zoom, self.middle_of_the_room(), next),
        }
    }

    pub(crate) fn actual(&self, zoom: Zoom) -> Zoom {
        self.about(zoom, self.middle_of_the_room(), Ratio::ACTUAL)
    }

    /// As the wheel zooms: `turned` points of it up zoom in, and down zoom out.
    pub(crate) fn wheeled(&self, zoom: Zoom, at: Point<Pixels>, turned: Pixels) -> Zoom {
        self.about(zoom, at, Ratio(self.ratio(zoom).0 * (f32::from(turned) * WHEEL).exp()))
    }

    /// As a pinch zooms: `by` is the share it grew by, so 0.1 is a tenth bigger.
    pub(crate) fn pinched(&self, zoom: Zoom, at: Point<Pixels>, by: f32) -> Zoom {
        self.about(zoom, at, Ratio(self.ratio(zoom).0 * (1.0 + by).max(0.0)))
    }

    /// The image moved `by` across the room, as far as its edges allow. A fitted image has nowhere to go.
    pub(crate) fn moved(&self, zoom: Zoom, by: Point<Pixels>) -> Zoom {
        let Zoom::At { ratio, middle } = zoom else { return zoom };
        let scale = ratio.0 / self.scale_factor;
        self.kept_in(ratio, (middle.0 - f32::from(by.x) / scale, middle.1 - f32::from(by.y) / scale))
    }

    /// With the middle that's really in the middle, so moving back from an edge starts at once.
    fn kept_in(&self, ratio: Ratio, middle: (f32, f32)) -> Zoom {
        let (origin, scale) = (self.origin(Zoom::At { ratio, middle }), ratio.0 / self.scale_factor);
        let middle = |origin: Pixels, room: Pixels| f32::from(room / 2.0 - origin) / scale;
        Zoom::At { ratio, middle: (middle(origin.x, self.room.width), middle(origin.y, self.room.height)) }
    }

    fn middle_of_the_room(&self) -> Point<Pixels> {
        point(self.room.width / 2.0, self.room.height / 2.0)
    }
}
