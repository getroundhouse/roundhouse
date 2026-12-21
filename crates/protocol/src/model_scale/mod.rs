//! Personal model choices shared by the hub and composer.
mod preferences;
mod recommended;
mod resolve;
#[cfg(test)]
mod tests;

pub use preferences::{ModelChoice, ModelPreferences, ModelSpeed, ScaleLevel, ScaleLevelId};
pub use recommended::{START_LEVEL, recommended};
