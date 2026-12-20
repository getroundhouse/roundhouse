use gpui_kit::Hsla;

use crate::colors::{Colors, Strength};
use crate::named::named;

named! {
    /// Where a card sits, which its surface, its edge, its shadow and its heading's colour follow.
    CardKind {
        /// Opens over what's there, such as a hover card.
        Over,
        /// Stays in place, such as a checkout note or a proposal choice.
        InPlace,
        /// Sits in the sidebar while something is under way or waiting, such as an update.
        SidebarStatus,
        /// A form set into the page, with an edge to keep it apart from the rows around it.
        Inset,
        /// Set in the chat's column, such as the compaction's summary.
        Chat,
        /// In the chat, waiting on you, such as a plan to approve.
        NeedsYou,
        /// In the chat, where the agent stopped short, such as a failed request.
        Stopped,
    }
}

pub(crate) const WASH: Strength = Strength::XSoft;
/// How strongly a tinted card's line takes its tint, so it reads as the card's rather than a grey stain.
const LINE_ON_A_WASH: Strength = Strength::Medium;

impl CardKind {
    pub(super) fn surface(self, colors: &Colors, surfaces: &crate::Surfaces) -> Hsla {
        match self {
            CardKind::Over => colors.over,
            CardKind::InPlace => surfaces.panel,
            CardKind::SidebarStatus => colors.sidebar_status,
            CardKind::Inset | CardKind::Chat => colors.inset,
            CardKind::NeedsYou => WASH.of(colors.needs_you),
            CardKind::Stopped => WASH.of(colors.stopped),
        }
    }

    pub(super) fn edge(self, colors: &Colors, surfaces: &crate::Surfaces) -> Option<Hsla> {
        match self {
            CardKind::InPlace => Some(surfaces.panel_edge),
            CardKind::SidebarStatus => Some(surfaces.sidebar_status_edge),
            CardKind::Over | CardKind::Inset => Some(colors.edge),
            CardKind::Chat | CardKind::NeedsYou | CardKind::Stopped => None,
        }
    }

    pub(super) fn casts_a_shadow(self) -> bool {
        self == CardKind::Over
    }

    pub(super) fn tint(self, colors: &Colors) -> Option<Hsla> {
        match self {
            CardKind::NeedsYou => Some(colors.needs_you),
            CardKind::Stopped => Some(colors.stopped),
            CardKind::Over | CardKind::InPlace | CardKind::SidebarStatus | CardKind::Inset | CardKind::Chat => None,
        }
    }

    pub(crate) fn line(self, colors: &Colors) -> Hsla {
        match self.tint(colors) {
            Some(tint) => LINE_ON_A_WASH.of(tint),
            None => colors.edge,
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn written(self) -> [String; 1] {
        [format!("{self:?}")]
    }
}
