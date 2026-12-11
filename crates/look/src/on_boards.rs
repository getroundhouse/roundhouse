//! What's being designed and isn't decided, built as it would be, for boards only. Nothing but a board uses it, and a
//! board uses each piece of it, as the policy tests hold, so what's chosen moves out of here and the rest is deleted.

use gpui_kit::component::h_flex;
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _, Window, div};

use crate::colors::colors;
use crate::mark::{Size, still};
use crate::typography::{Type, Typeset as _};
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

/// The mark beside the name, as the site has them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lockup {
    /// The mark in copper and the name in the text's colour, where the brand leads, as in the site's header.
    Full,
    /// The mark in the fan's grey and the name muted, where it signs off, as in the site's footer.
    Quiet,
}

/// The name's size and the room before it, as shares of the mark's width: a mark 26 wide has the name at 15, as the
/// site's header has them, and 8 after it, so the name is one of its capitals' height from the fan's widest dots, which
/// stop a point inside the mark's box.
const NAME: f32 = 15.0 / 26.0;
const BEFORE_NAME: f32 = 8.0 / 26.0;

/// The mark at rest beside the name, sized by the mark, so the two keep their proportions at any size.
pub fn lockup(lockup: Lockup) -> Undecided {
    Undecided::new(move |window, cx| {
        let colors = colors(cx);
        let (fan, name) = match lockup {
            Lockup::Full => (colors.brand, colors.text),
            Lockup::Quiet => (Work::NoPr.fan(colors), colors.text_muted),
        };
        let mark = Size::Row.width(window);
        h_flex()
            .gap(mark * BEFORE_NAME)
            .child(still(mark, fan))
            .child(div().typeset(Type::Heading, window).text_size(mark * NAME).text_color(name).child("Roundhouse"))
            .into_any_element()
    })
}
