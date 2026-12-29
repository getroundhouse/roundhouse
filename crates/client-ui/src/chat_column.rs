//! The first prompt lands in the same column the transcript will draw it in.

use gpui_kit::{Pixels, Window, px};
use look::{Reach, Space};

/// Wide windows keep lines short enough to read.
pub const WIDTH: Pixels = px(848.0);
/// The composer reaches past the column on both sides so the text sits inside its edges.
pub const COMPOSER_WIDTH: Pixels = px(896.0);
/// Between events and above the first event on desktop.
pub const ROW_GAP: Space = Space::Large;
/// Below the last row and above a jump target.
pub const EDGE: Space = Space::Small;
/// The list leaves room for the outline, then each row adds its own margin.
pub const OUTLINE: Space = Space::Medium;
pub const MARGIN: Space = Space::Large;
/// Leave room at the left so the person's words stand apart from the agent's.
pub const PROMPT_SHARE: f32 = 0.8;

pub fn top(window: &Window) -> Space {
    match Reach::of(window) {
        Reach::Desk => ROW_GAP,
        Reach::Handheld => EDGE,
    }
}

pub fn width(pane: Pixels) -> Pixels {
    (pane - (OUTLINE.size() + MARGIN.size()) * 2.0).clamp(px(1.0), WIDTH)
}
