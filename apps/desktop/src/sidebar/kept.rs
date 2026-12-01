use std::collections::HashSet;
use std::ops::Range;

use gpui_kit::Pixels;
use protocol::model::{RepoId, WorkspaceId};

use super::LineId;
use super::drag::Dragging;
use crate::reorder::{Hold, Places};
use client_core::workspace_order::Sort;

#[derive(Default)]
pub(crate) struct Kept {
    pub(super) places: Places<LineId>,
    /// Until what comes after and the project's row have both got to their places.
    pub(super) folding: HashSet<RepoId>,
    /// As of the last frame, which a dragged project's place is worked out from.
    pub(super) groups: Vec<(RepoId, Range<Pixels>)>,
    pub(super) dragging: Option<Dragging>,
    pub(super) hold: Hold<Sort>,
    /// So the button it's from shows wherever the pointer is.
    pub(super) sort_menu_open: bool,
    /// The workspace whose row is held pressed. GPUI has a pressed row say the pointer has left it at the first move,
    /// and a quick press moves, so until the press is let go the pointer is taken to be where it was.
    pub(super) pressed: Option<WorkspaceId>,
}

impl Kept {
    /// So neither the pointer nor the menu of orders can be taken to be on it once it's drawn again.
    pub(crate) fn not_drawn(&mut self) {
        self.hold.not_drawn();
        self.sort_menu_open = false;
        self.pressed = None;
        if let Some(dragging) = &mut self.dragging {
            dragging.not_drawn();
        }
    }
}
