use gpui_kit::{Hsla, SharedString, rgb};

use super::{Chip, ChipKind, ChipSize};
use crate::colors::Colors;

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

pub fn proposal_chip(stands: ProposalStands, title: impl Into<SharedString>) -> Chip {
    let chip = crate::chip(ChipKind::Proposal, ChipSize::Small, title);
    match stands {
        ProposalStands::Waiting => chip.tinted(blue),
        ProposalStands::Answered => chip,
        ProposalStands::Withdrawn => chip.tinted(faint).gone(true),
    }
}

pub fn unresolved_chip(size: ChipSize, name: impl Into<SharedString>) -> Chip {
    crate::chip(ChipKind::WorkspaceOrChat, size, name).leads_nowhere()
}
