//! What's being designed and isn't decided, built as it would be, for boards only. Nothing but a board uses it, and a
//! board uses each piece of it, as the policy tests hold, so what's chosen moves out of here and the rest is deleted.

use gpui_kit::{AnyElement, App, IntoElement, RenderOnce, SharedString, Window};

use crate::{Chip, ChipKind, ChipSize, Signal, Work};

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

/// A workspace's chip or a chat's, with the mark the sidebar and a chat's tab show, as O2 and O4 on the board for
/// agents working together chose.
pub fn chip_with_signal(signal: Signal, work: Work, title: impl Into<SharedString>) -> Chip {
    crate::chip(ChipKind::Subagent, ChipSize::Regular, title).signalled(signal, work)
}

/// `chip`, giving way in a line too narrow for it by cutting off its name, as O7 on the board for agents working
/// together has it at a phone's width.
pub fn shrinking(chip: Chip) -> Chip {
    chip.shrinking()
}
