//! The browser's private contexts, each with its tabs, those its pages open included.

mod following;
mod ids;
mod known;
mod numbers;
mod opening;
mod page_state;
mod tab;
#[cfg(test)]
mod tests;

pub use ids::{ContextId, TargetId};
pub use known::TABS_AT_ONCE;
pub(crate) use numbers::{BackendNodeId, Node};
pub use numbers::{ElementNumber, Named, Unnumbered};
pub(crate) use opening::ANSWERED_WITHIN;
pub use opening::{Contexts, TabError};
pub(crate) use page_state::PageState;
pub use page_state::{Dialog, DialogKind};
pub(crate) use tab::unless_dialog;
pub use tab::{Screenshot, Showing, Tab, TabEvents};
