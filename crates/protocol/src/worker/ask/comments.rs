use serde::{Deserialize, Serialize};

use crate::model::DiffComment;

/// The one being written isn't among them, since it isn't saved yet.
#[derive(Clone, Copy, Debug)]
pub struct ReadDiffComments;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DiffComments {
    /// Oldest first.
    pub comments: Vec<DiffComment>,
}
