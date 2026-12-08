//! The browser's private contexts, each with its tabs, those its pages open included.

mod following;
mod ids;
mod known;
mod opening;
mod tab;
#[cfg(test)]
mod tests;

pub use ids::{ContextId, TargetId};
pub use known::TABS_AT_ONCE;
pub use opening::{Contexts, TabError};
pub use tab::{Screenshot, Showing, Tab, TabEvents};
