use gpui_kit::{Pixels, Window, px};

use crate::dimensions::Reach;
use crate::icon_sizes::IconSize;
use crate::named::named;
use crate::space::Space;
use crate::typography::Type;

named! {
    /// How big a control is, such as a button or a field.
    ControlSize {
        /// Set in a line of text or a row one line tall, such as a tab or a call's line.
        Small,
        /// A bar's controls, along a pane's edge, or a card's or a page's own action, set apart from its text.
        Regular,
        /// On its own, such as a dialog's buttons or the one thing an empty pane says to do.
        Large,
    }
}

impl ControlSize {
    /// How tall a control of this size is, and how wide too, for one that's only an icon.
    pub fn height(self, window: &Window) -> Pixels {
        self.height_at(Reach::of(window))
    }

    pub(crate) const fn height_at(self, reach: Reach) -> Pixels {
        match reach {
            Reach::Desk => match self {
                ControlSize::Small => px(24.0),
                ControlSize::Regular => px(28.0),
                ControlSize::Large => px(32.0),
            },
            Reach::Handheld => match self {
                ControlSize::Small => px(32.0),
                ControlSize::Regular => px(36.0),
                ControlSize::Large => px(44.0),
            },
        }
    }

    /// A step of space, so it's the same at both reaches. Something that lines the words up with an edge past the
    /// button takes the button out by this.
    pub const fn padding(self) -> Pixels {
        match self {
            ControlSize::Small => Space::Small.size(),
            ControlSize::Regular => Space::Medium.size(),
            ControlSize::Large => Space::Large.size(),
        }
    }

    /// Something that lines the icon up with an edge past the square takes the square out by this.
    pub fn inset(self, window: &Window) -> Pixels {
        (self.height(window) - self.icon().size(window)) / 2.0
    }

    /// A detail for a small one, since it's set among text.
    pub const fn text(self) -> Type {
        match self {
            ControlSize::Small => Type::Detail,
            ControlSize::Regular | ControlSize::Large => Type::Body,
        }
    }

    pub const fn icon(self) -> IconSize {
        match self {
            ControlSize::Small | ControlSize::Regular => IconSize::Regular,
            ControlSize::Large => IconSize::Large,
        }
    }

    pub const fn icon_with_words(self) -> IconSize {
        match self {
            ControlSize::Small => IconSize::Small,
            ControlSize::Regular => IconSize::Regular,
            ControlSize::Large => IconSize::Large,
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn written(self) -> [String; 5] {
        let pixels = |pixels: Pixels| format!("{}px", f32::from(pixels));
        [
            format!("{self:?}"),
            pixels(self.height_at(Reach::Desk)),
            pixels(self.padding()),
            format!("{:?}", self.text()),
            pixels(self.height_at(Reach::Handheld)),
        ]
    }
}
