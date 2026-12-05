use protocol::model::TextHash;

use crate::hunk::{Patch, Side, lines};

/// What a patch makes of a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Applied {
    /// The text was the one the patch was made from, or was already exactly what the patch makes of it, as after a
    /// patch sent again.
    AsMade(String),
    /// The text had other changes, and each hunk was found once, as the patch was made from it.
    OverChanges(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotApplied {
    /// A hunk wasn't found, was found in more than one place, or was found as the patch leaves it. A hunk found twice
    /// is refused rather than put where it's nearest its line, and one found as the patch leaves it rather than taken
    /// as applied, since another change can leave the same lines. So a patch sent again after other changes isn't
    /// applied.
    ///
    /// A hunk found once is in the right place only if its lines were found once in the text the patch was made from,
    /// and the hunk as the patch leaves it nowhere there. That text is the sender's, so whoever makes a patch makes it
    /// so, as far as the whole text allows. Even then, another change to a hunk's own lines, its context included, can
    /// make them fit a place nearby, and the hunk is applied there: no patch found by its lines alone can tell.
    Conflict,
    /// The text is the one the patch says it was made from, and a hunk isn't at the line it says it's at.
    Unfit,
}

impl Patch {
    /// Applies the patch to `text`, which `made_from` says the text it was made from hashed to.
    pub fn apply(&self, text: &str, made_from: &TextHash) -> Result<Applied, NotApplied> {
        let lines = lines(text);
        if TextHash::of(text) == *made_from {
            return self.at_its_lines(&lines, Side::Old).map(Applied::AsMade).ok_or(NotApplied::Unfit);
        }
        // Each hunk as the patch leaves it, where the patch says, so the text was what it makes of the text it was
        // made from, if taking them out gives that text.
        if let Some(before) = self.at_its_lines(&lines, Side::New)
            && TextHash::of(&before) == *made_from
        {
            return Ok(Applied::AsMade(text.to_string()));
        }
        self.where_found(&lines).map(Applied::OverChanges).ok_or(NotApplied::Conflict)
    }
}
