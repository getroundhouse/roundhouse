//! What's being designed and isn't decided, built as it would be, for boards only. Nothing but a board uses it, and a
//! board uses each piece of it, as the policy tests hold, so what's chosen moves out of here and the rest is deleted.

use gpui_kit::component::h_flex;
use gpui_kit::{
    AnyElement, App, Hsla, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _, Window, div, rgb,
};

use crate::colors::{Colors, colors};
use crate::mark::{Size, still};
use crate::typography::{Type, Typeset as _};
use crate::{Chip, ChipKind, ChipSize, Signal, Work};

mod picking;

pub use picking::{
    Does, Ends, Held, Made, Pictured, Says, Slot, adding_row, captioned, checkbox, chosen_line, doing_row,
    doing_row_that, held_row, held_rows, owned_by, pick_row, pictured_row, plain_row, project_row, row_failed, row_of,
    said_line, said_row, search_row, searching, select, select_opening, well, well_rows, well_rule,
};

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

/// A workspace's chip or a chat's among a reply's words, with the mark the sidebar and a chat's tab show.
pub fn small_chip_with_signal(signal: Signal, work: Work, title: impl Into<SharedString>) -> Chip {
    crate::chip(ChipKind::Subagent, ChipSize::Small, title).signalled(signal, work)
}

/// A blue no status takes yet, as strong as the green and the red, while a proposal waits for your answer. A draft
/// until a proposal's chip is built, when it joins the palette.
const WAITING_BLUE: u32 = 0x60_a8fa;

/// Where a proposal stands, as its chip among a reply's words shows it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ProposalStands {
    /// Waiting for your answer.
    Waiting,
    Answered,
    Withdrawn,
}

fn blue(_: &Colors) -> Hsla {
    rgb(WAITING_BLUE).into()
}

fn faint(colors: &Colors) -> Hsla {
    colors.text_faint
}

/// A proposal's small chip among a reply's words, as O13 on the board for agents working together chose: its icon blue
/// while it waits for you, as a call's proposal chip once answered, and faint with its name struck through once
/// withdrawn.
pub fn proposal_chip(stands: ProposalStands, title: impl Into<SharedString>) -> Chip {
    let chip = crate::chip(ChipKind::Proposal, ChipSize::Small, title);
    match stands {
        ProposalStands::Waiting => chip.tinted(blue),
        ProposalStands::Answered => chip,
        ProposalStands::Withdrawn => chip.tinted(faint).gone(true),
    }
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
