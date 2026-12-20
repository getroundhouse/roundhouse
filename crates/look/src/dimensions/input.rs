use gpui_kit::Window;

use super::DrawnFor;

/// A component responds as its input asks, so no screen does. A component asks the window for it, with [`Input::of`],
/// and the window has the one in the [`crate::Combination`] it was given, so part of a window can be drawn for another,
/// with [`DrawnFor::around`]. It can change while the app runs, as a trackpad is attached to a tablet. *Unconfirmed.*
/// *Not built:* a tap over at least 44 points, as iOS asks, whatever size a button is drawn, so what's tapped is drawn
/// that large instead.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Input {
    Pointer,
    Touch,
}

impl Input {
    /// What it's called, such as where a board shows what's drawn for it.
    pub const fn name(self) -> &'static str {
        match self {
            Input::Pointer => "pointer",
            Input::Touch => "touch",
        }
    }

    /// The input what's being drawn in `window` is for: the nearest [`DrawnFor::around`]'s, or else the window's. A
    /// handler finds the window's, since it runs after the drawing, so what's built as a handler runs, such as a menu,
    /// is told the input where it was drawn.
    ///
    /// # Panics
    ///
    /// When the window was given no combination. A default would show a pointer's tooltips on a phone without saying
    /// so.
    #[expect(clippy::expect_used, reason = "whatever opens a window gives it its combination, and this says how")]
    pub fn of(window: &Window) -> Input {
        *window.context::<Input>().expect("the window has no input: whatever opens it calls `Combination::give_to`")
    }
}

impl DrawnFor for Input {
    fn drawing<R>(self, window: &mut Window, step: impl FnOnce(&mut Window) -> R) -> R {
        window.with_context(self, step)
    }
}
