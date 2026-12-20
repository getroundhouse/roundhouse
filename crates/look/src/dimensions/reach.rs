use gpui_kit::Window;

use super::DrawnFor;
use crate::typography::rem;

/// Which device what's drawn is for. A size asks the window for it, with [`Reach::of`], and the window has the one in
/// the [`crate::Combination`] it was given, so part of a window can be drawn for another, with [`DrawnFor::around`].
///
/// An app gives every window it opens the same one, in the combination it gives [`crate::apply`], which the kit holds
/// once for the whole app: the desktop app and its tests `Desk`, and the iOS app and its tests `Handheld`.
/// *Unconfirmed.*
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reach {
    Desk,
    Handheld,
}

impl Reach {
    pub const ALL: [Reach; 2] = [Reach::Desk, Reach::Handheld];

    /// What it's called, such as where a board shows what's drawn for it.
    pub const fn name(self) -> &'static str {
        match self {
            Reach::Desk => "desk",
            Reach::Handheld => "handheld",
        }
    }

    /// The reach what's being drawn in `window` is for: the nearest [`DrawnFor::around`]'s, or else the window's. A
    /// handler finds the window's, since it runs after the drawing.
    ///
    /// # Panics
    ///
    /// When the window was given no combination. A default would draw a desk's sizes on a handheld without saying so.
    #[expect(clippy::expect_used, reason = "whatever opens a window gives it its combination, and this says how")]
    pub fn of(window: &Window) -> Reach {
        *window.context::<Reach>().expect("the window has no reach: whatever opens it calls `Combination::give_to`")
    }
}

/// So is the rem, which sizes what's in rems: a desk's text, and the kit's.
impl DrawnFor for Reach {
    fn drawing<R>(self, window: &mut Window, step: impl FnOnce(&mut Window) -> R) -> R {
        window.with_rem_size(Some(rem(self)), |window| window.with_context(self, step))
    }
}
