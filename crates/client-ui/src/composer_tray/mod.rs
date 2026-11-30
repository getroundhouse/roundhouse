//! Live chat state docked directly above the composer: queued prompts, the agent's current steps, or both stacked in
//! one frame. On desktop it sits inset above the composer's top edge with rounded top corners; on handheld it spans
//! the screen between horizontal rules.

mod steps;
#[cfg(test)]
mod tests;
mod tray;

pub use steps::{StepsTrayState, steps_tray};
pub use tray::{TRAY_ROWS_MOST_HEIGHT, composer_tray};
