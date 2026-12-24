use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;

use gpui_kit::Pixels;
use protocol::client::sidebar::{SectionId, Sections};
use protocol::model::{ProjectId, WorkspaceId};

use super::LineId;
use super::drag::{Dragged, Dragging, Over};
use super::grouping::{Counts, Order};
use crate::reorder::{Hold, Places};

#[derive(Default)]
pub(crate) struct Kept {
    pub(super) places: Places<LineId>,
    /// Projects just folded or unfolded, until what comes after and the project's row have both got to their places.
    pub(super) folding: HashSet<ProjectId>,
    /// The last frame’s movable groups, without Pinned or Unsorted.
    pub(super) groups: Vec<(Dragged, Range<Pixels>)>,
    pub(super) dragging: Option<Dragging>,
    pub(super) workspace_drag: Option<super::drag::workspace::Drag>,
    pub(super) over: Over,
    pub(super) hold: Hold<Order>,
    /// One publication for both placing and drawing the lines of this frame.
    pub(super) sections: Arc<Sections>,
    /// The hub is too old to keep sections. Losing touch with it leaves the layout alone.
    pub(super) without_sections: bool,
    /// Whether sections and pins can be changed, which needs the hub to be there and the list to be its latest.
    pub(super) editable: bool,
    /// Creation and the subscription that first shows the new section can arrive in either order.
    pub(super) reveal: Option<SectionId>,
    pub(super) folding_sections: HashSet<SectionId>,
    pub(super) counts: Vec<Counts>,
    /// The workspace whose row is held pressed. GPUI has a pressed row say the pointer has left it at the first move,
    /// and a quick press moves, so until the press is let go the pointer is taken to be where it was.
    pub(super) pressed: Option<WorkspaceId>,
    pub(super) pointing_at: Option<WorkspaceId>,
}

impl Kept {
    /// Takes the pointer to be off the sidebar once it shows again.
    pub(crate) fn not_drawn(&mut self) {
        self.hold.not_drawn();
        self.pressed = None;
        self.pointing_at = None;
        self.over = Over::default();
    }
}
