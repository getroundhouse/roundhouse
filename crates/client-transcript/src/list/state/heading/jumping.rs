use gpui_kit::px;
use look::motion::Scrolling;

use super::super::{Keeping, State};

/// In windows' heights.
const SLIDES_UP_TO: f32 = 2.0;
/// In windows' heights above the latest row. Sliding further would pass rows too quickly to follow, and load pages of
/// history nobody would see. A jump is a window or more, so it doesn't look like a stumble.
const SLIDES_FROM: f32 = 1.0;

impl State {
    pub(in crate::list) fn head_to_latest(&mut self, scrolling: Scrolling) {
        if self.is_following() {
            return;
        }
        let (furthest, tall) = (self.furthest(), self.tall());
        if furthest - self.scrolled() > tall * SLIDES_UP_TO {
            self.go_to(furthest - tall * SLIDES_FROM);
        }
        self.keeping = Keeping::ToLatest(scrolling);
    }

    pub(in crate::list) fn is_heading_to_latest(&self) -> bool {
        matches!(self.keeping, Keeping::ToLatest(_))
    }

    /// While it's heading to the latest row, moves on by all but the share of what's left that `move_on` says is still
    /// to go. Once none is, it's there, and keeps to it.
    pub(in crate::list) fn head_on(&mut self, move_on: impl FnOnce(&mut Scrolling) -> f32) {
        let Keeping::ToLatest(scrolling) = &mut self.keeping else {
            return;
        };
        let share_to_go = move_on(scrolling);
        if share_to_go <= 0.0 {
            self.go_to_latest();
            return;
        }
        let to_go = (self.furthest() - self.down(&self.heights)).max(px(0.0));
        self.moved += to_go * (1.0 - share_to_go);
    }
}
