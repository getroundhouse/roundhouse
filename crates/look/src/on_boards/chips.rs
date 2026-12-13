//! Chips as the board for agents working together chose them.

use gpui_kit::{Hsla, SharedString, rgb};

use crate::colors::Colors;
use crate::{Chip, ChipKind, ChipSize};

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

/// Anything drawn as a chip that can't be resolved, as O14 and O15 on the board for agents working together chose: a
/// link to nothing on this hub, or to an issue or a pull request the hub can't see. Its mark is a broken chain in the
/// colour of what went wrong, and its words are muted.
pub fn unresolved_chip(size: ChipSize, name: impl Into<SharedString>) -> Chip {
    crate::chip(ChipKind::WorkspaceOrChat, size, name).leads_nowhere()
}
