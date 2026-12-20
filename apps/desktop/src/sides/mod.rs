//! How far each sidebar has slid is kept here rather than by a view, since the window and the workspace's header both
//! lay out by the left one. The window works it out once as it starts a frame, so no two views disagree.

mod clearance;

pub(crate) use clearance::{
    AtTheTop, MenusButton, WINDOW_BUTTONS_INSET, WINDOWS_BUTTONS_WIDTH, WindowButtons, clearance, corner_starts,
    placed_buttons, toggle_starts,
};

#[cfg(test)]
mod tests;

mod frame;
mod placement;

pub(crate) use frame::frame;
#[cfg(test)]
pub(crate) use placement::Chosen;
use placement::Sides;
pub(crate) use placement::{Beside, Side, Sidebar, between, dismiss, place, sliding};
#[cfg(test)]
use placement::{Change, Placed, dragged};
