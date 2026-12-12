//! What every `on_boards` module builds its pieces as.

use gpui_kit::{AnyElement, App, IntoElement, RenderOnce, Window};

type Build = Box<dyn FnOnce(&mut Window, &mut App) -> AnyElement>;

/// A piece built as it's drawn, so what it asks the window, such as its reach, is what the board draws it for.
#[derive(IntoElement)]
pub struct Undecided(Build);

impl Undecided {
    /// What every crate's `on_boards` builds its pieces with.
    pub fn new(build: impl FnOnce(&mut Window, &mut App) -> AnyElement + 'static) -> Undecided {
        Undecided(Box::new(build))
    }
}

impl RenderOnce for Undecided {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        (self.0)(window, cx)
    }
}
