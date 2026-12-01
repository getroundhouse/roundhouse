use gpui_kit::Hsla;

use crate::named::named;

named! {
    /// How strongly a colour is drawn over another, as a step rather than a number of its own. A colour faded for
    /// something else, such as the mark's own drawing, takes none.
    Strength {
        /// Under the pointer.
        XXSoft,
        /// What's chosen in a list, and a wash.
        XSoft,
        /// Pressed, and a stronger wash.
        Soft,
        /// A line on a wash, and each match of what's found.
        Medium,
        /// What's selected in text, and the edge of what's washed.
        Strong,
        /// A strong edge, and the match being shown.
        XStrong,
        /// What's faded but still read, such as a sidebar's heading.
        XXStrong,
    }
}

impl Strength {
    pub const fn share(self) -> f32 {
        match self {
            Strength::XXSoft => 0.06,
            Strength::XSoft => 0.09,
            Strength::Soft => 0.12,
            Strength::Medium => 0.2,
            Strength::Strong => 0.3,
            Strength::XStrong => 0.55,
            Strength::XXStrong => 0.75,
        }
    }

    #[expect(clippy::disallowed_methods, reason = "the one place a role is drawn at a strength")]
    pub fn of(self, color: Hsla) -> Hsla {
        color.opacity(self.share())
    }

    /// `shown` of the way from none of it, at 0, to all, at 1.
    #[expect(clippy::disallowed_methods, reason = "a strength, faded as what's drawn with it fades")]
    pub fn of_fading(self, color: Hsla, shown: f32) -> Hsla {
        color.opacity(self.share() * shown.clamp(0., 1.))
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn written(self) -> [String; 2] {
        [format!("{self:?}"), format!("{}%", (self.share() * 100.).round())]
    }
}
