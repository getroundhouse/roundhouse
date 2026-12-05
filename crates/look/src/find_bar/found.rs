use written_counts::whole;

/// What the find bar says of the matches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found {
    /// Which match is shown, from 0, while one is.
    pub shown: Option<usize>,
    pub total: usize,
    pub counted: Counted,
}

/// How much of what's looked in the count covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Counted {
    All,
    /// There may be more still to count.
    Counting,
    /// Only what's loaded was looked through, so there may be more that wasn't.
    Loaded,
}

impl Found {
    /// `…` while there may be more to count, and `+` when there may be more that weren't looked for.
    pub fn said(&self) -> String {
        let mark = match self.counted {
            Counted::All => "",
            Counted::Counting => "…",
            Counted::Loaded => "+",
        };
        match (self.shown, self.counted) {
            (Some(shown), _) => format!("{} of {}{mark}", whole(shown + 1), whole(self.total)),
            (None, _) if self.total > 0 => format!("{} found{mark}", whole(self.total)),
            (None, Counted::All) => "No matches".to_string(),
            (None, Counted::Counting) => "Finding…".to_string(),
            (None, Counted::Loaded) => "No matches loaded".to_string(),
        }
    }
}
