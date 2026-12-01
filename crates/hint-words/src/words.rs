use serde::{Deserialize, Serialize};

use crate::PickedFrom;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct HintWord {
    pub text: String,
    /// Whether it's written as hinted where it's hyphenated and heard spaced or joined, as a package's name is. The
    /// workspace's own names aren't, since a person says their words in prose too, such as "the stale reports" for
    /// `stale-reports`.
    pub spelled: bool,
}

/// `words` most immediate first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picked {
    pub words: Vec<HintWord>,
    pub from: PickedFrom,
}
