//! What each way of setting a title may replace, so that rule is written once for workspaces and chats.

#[cfg(test)]
use protocol::model::{Title, TitleSource};

#[cfg(test)]
use super::{Store, StoreError, lock};

#[cfg(test)]
mod tests;

pub(crate) mod decisions;
mod exchanges;
mod manual;
mod title_rows;
pub(crate) use title_rows::{Renamed, TitleTarget};
pub use title_rows::{Retitle, Retitled};

pub(crate) mod updates;
