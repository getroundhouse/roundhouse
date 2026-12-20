use gpui_kit::{App, Pixels, Window, px};

use crate::control_sizes::ControlSize;
use crate::dimensions::Reach;
use crate::icon_sizes::IconSize;
use crate::named::named;
use crate::typography::Type;

named! {
    /// How big a chip is, each part smaller in a smaller chip, so a small one is a regular one made smaller rather than
    /// squeezed.
    ChipSize {
        /// Set in a line as tall as a small control, such as a call's line.
        Regular,
        /// Set among a paragraph's words, shorter than a line of them, so a chip on the line above or below doesn't
        /// touch it.
        Small,
    }
}

impl ChipSize {
    pub fn height(self, window: &Window) -> Pixels {
        self.height_at(Reach::of(window))
    }

    /// A regular one is as tall as a small control at each reach, as a pill is, so the three sit in one line. A small
    /// one is shorter than a line of a paragraph's words, and grows on a handheld as they do.
    pub(crate) const fn height_at(self, reach: Reach) -> Pixels {
        match (self, reach) {
            (ChipSize::Regular, reach) => ControlSize::Small.height_at(reach),
            (ChipSize::Small, Reach::Desk) => px(20.0),
            (ChipSize::Small, Reach::Handheld) => px(24.0),
        }
    }

    pub const fn text(self) -> Type {
        match self {
            ChipSize::Regular => Type::Body,
            ChipSize::Small => Type::Detail,
        }
    }

    pub const fn mark(self) -> IconSize {
        match self {
            ChipSize::Regular => IconSize::Regular,
            ChipSize::Small => IconSize::Small,
        }
    }

    /// On a whole device pixel, as GPUI puts a glyph's baseline, so a chip set among words sits on their baseline.
    pub fn baseline(self, window: &Window, cx: &App) -> Pixels {
        let text = self.text();
        let below = crate::baseline::below_middle(&text.family(cx), text.size(window), window);
        let scale = window.scale_factor();
        px(crate::baseline::nearest_pixel((self.height(window) / 2.0 + below).scale(scale)).0 / scale)
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn written(self) -> [String; 5] {
        let pixels = |reach| format!("{}px", f32::from(self.height_at(reach)));
        [
            format!("{self:?}"),
            pixels(Reach::Desk),
            format!("{:?}", self.text()),
            format!("{:?}", self.mark()),
            pixels(Reach::Handheld),
        ]
    }
}
