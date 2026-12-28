//! A client names the cells it wants kept through a resize, such as its view's top and its selection's ends, and is
//! told where each went, since a new size starts a new numbering.

use serde::{Deserialize, Serialize};

use super::{Numbering, TerminalPoint};

/// The most cells a client names to keep: its view's top and its selection's ends, with room to spare. The worker
/// keeps a reference to each while it resizes, which costs a little on every change to the terminal while it's kept.
pub const MOST_KEPT_POINTS: usize = 8;

/// In the order they were named. `None` for a cell in another numbering than the one named, or one the terminal no
/// longer keeps.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TerminalFitReply {
    #[n(1)]
    pub numbering: Numbering,
    #[n(2)]
    pub kept: Vec<Option<TerminalPoint>>,
}
