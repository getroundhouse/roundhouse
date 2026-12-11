use gpui_kit::{App, Global, Window};

use super::{DrawnFor, Input, Reach};

/// What's drawn is drawn in a combination, which is one value of each dimension. A window is given one as it opens, and
/// part of it can be drawn in another, with [`DrawnFor::around`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Combination {
    pub reach: Reach,
    pub input: Input,
}

impl Combination {
    /// A desk's reach, with a pointer: the desktop app, on a Mac, Windows or Linux.
    pub const COMPUTER: Combination = Combination { reach: Reach::Desk, input: Input::Pointer };
    /// A handheld's reach, with touch: the iPhone app.
    pub const PHONE: Combination = Combination { reach: Reach::Handheld, input: Input::Touch };

    /// What it's called, for one of the few that are real, such as where a board shows what's drawn for it.
    pub const fn name(self) -> Option<&'static str> {
        match self {
            Combination::COMPUTER => Some("computer"),
            Combination::PHONE => Some("phone"),
            Combination { .. } => None,
        }
    }

    /// The combination what's being drawn in `window` is for, as [`Reach::of`] and [`Input::of`] say.
    pub fn of(window: &Window) -> Combination {
        Combination { reach: Reach::of(window), input: Input::of(window) }
    }

    /// Whatever opens a window calls it before the window's first frame. The window is drawn again with it, so it can
    /// be given another as its input changes.
    pub fn give_to(self, window: &mut Window) {
        window.set_context(self.reach);
        window.set_context(self.input);
        window.refresh();
    }

    /// Gives `window` the combination the app gave [`crate::apply`], as whatever opens one of the app's windows does
    /// before its first frame.
    ///
    /// # Panics
    ///
    /// When the app hasn't called [`crate::apply`].
    #[expect(clippy::expect_used, reason = "an app applies its theme before it opens a window, and this says so")]
    pub fn give_the_apps_to(window: &mut Window, cx: &App) {
        let TheApps(combination) = cx.try_global::<TheApps>().expect("the app has no combination: call `look::apply`");
        combination.give_to(window);
    }
}

/// The combination the app gave [`crate::apply`]. It's read only as a window opens, since what's drawn asks its window.
pub(crate) struct TheApps(pub(crate) Combination);

impl Global for TheApps {}

impl DrawnFor for Combination {
    fn drawing<R>(self, window: &mut Window, step: impl FnOnce(&mut Window) -> R) -> R {
        self.reach.drawing(window, |window| self.input.drawing(window, step))
    }
}
