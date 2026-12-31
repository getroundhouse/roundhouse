use gpui_kit::{Pixels, px};

use super::Line;
use super::ticks::MOST_TICKS;

/// Past the rail, not past the screen. A little slack lets the thumb settle before lifting.
const PULL: Pixels = px(44.0);
const RELEASE: Pixels = px(28.0);

/// The pointer is relative to the ticks. The anchor’s y is relative to the centre of the chat.
#[derive(Clone, Copy, Default)]
pub(super) struct Position {
    pub first: usize,
    pub count: usize,
    pub pitch: Pixels,
    pub focus: usize,
    pub anchor: usize,
    pub y: Pixels,
    pub pull: Option<f32>,
    pub latest: bool,
}

impl Position {
    /// A queued prompt can change rows, and loading an earlier prompt can change the numbers.
    /// Keep both the prompt at rest and the one under the pointer by their event identities.
    pub(super) fn follow(&mut self, old: &[Line], new: &[Line]) {
        let locate = |index: usize| {
            let seq = old.get(index)?.seq();
            new.iter().position(|line| line.seq() == seq)
        };
        let slot = self.anchor.saturating_sub(self.first);
        self.anchor = locate(self.anchor).unwrap_or(self.anchor).min(new.len() - 1);
        self.focus = locate(self.focus).unwrap_or(self.anchor);
        self.first = self.anchor.saturating_sub(slot).min(new.len().saturating_sub(MOST_TICKS));
    }

    /// A tall pane can show more prompts than there are ticks. Keep the pointed row on the strip.
    pub(super) fn focus_row(&mut self, index: usize) {
        self.latest = false;
        self.focus = index;
        self.first = self.first.clamp(index.saturating_sub(self.slots() - 1), index);
    }

    pub(super) fn slots(self) -> usize {
        self.count.min(MOST_TICKS)
    }

    pub(super) fn half(self) -> Pixels {
        self.pitch * small(self.slots()) / 2.0
    }

    pub(super) fn aim(&mut self, y: Pixels, touch: bool, reduced: bool, height: Pixels) {
        let slot = (0..self.slots()).find(|i| y < self.pitch * small(i + 1) - self.half()).unwrap_or(self.slots() - 1);
        self.focus = self.first + slot;
        self.anchor = self.focus;
        self.y = if touch {
            self.pitch * (small(slot) + 0.5) - self.half()
        } else {
            // Use the whole pane, leaving room for neighbours beyond either end of the visible ticks.
            let inset = |more| if more { px(120.0) } else { px(48.0) }.min(height / 3.0);
            let start = inset(self.first > 0) - height / 2.0;
            let end = height / 2.0 - inset(self.first + self.slots() < self.count);
            start + (end - start) * (small(slot) / small((self.slots() - 1).max(1)))
        };
        let past = y - self.half();
        self.pull = (touch && past >= -self.pitch).then(|| (past / PULL).clamp(0.0, 1.0));
        self.latest = touch && past >= if self.latest { RELEASE } else { PULL };
        if touch && !reduced {
            // Keep scrolling up as the thumb goes down, with more resistance past the last mark.
            let travel = (past + self.pitch / 2.0).max(px(0.0)) * 0.8;
            self.y -= px(56.0) * (travel / (px(56.0) + travel));
        }
    }
}

pub(super) fn small(count: usize) -> f32 {
    f32::from(u16::try_from(count).unwrap_or(u16::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn past_the_rail_the_bubbles_keep_moving_up_until_lift_or_a_retreat() {
        let mut pos = Position { pitch: px(24.0), count: 300, ..Position::default() };
        let bottom = pos.half();
        pos.aim(bottom - pos.pitch / 2.0, true, false, px(600.0));
        let last = pos.y;
        pos.aim(bottom + px(24.0), true, false, px(600.0));
        let partway = pos.y;
        assert!(!pos.latest);
        pos.aim(bottom + px(45.0), true, false, px(600.0));
        assert!(pos.latest);
        assert!(pos.y < partway && partway < last);
        assert_eq!(pos.focus, 12, "the shortcut works even hundreds of prompts from the end");
        pos.aim(bottom + px(32.0), true, false, px(600.0));
        assert!(pos.latest, "a little slack on lift");
        pos.aim(bottom + px(26.0), true, false, px(600.0));
        assert!(!pos.latest);
    }

    #[test]
    fn the_shortcut_is_touch_only_and_needs_no_motion() {
        let mut pos = Position { pitch: px(24.0), count: 1, ..Position::default() };
        pos.aim(px(100.0), false, false, px(600.0));
        assert!(!pos.latest && pos.pull.is_none());
        pos.aim(px(100.0), true, true, px(600.0));
        assert!(pos.latest);
        assert_eq!(pos.y, px(0.0));
    }
}
