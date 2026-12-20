use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Mark {
    Same,
    Removed,
    Added,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct NumberedLine {
    pub(crate) mark: Mark,
    /// Before the change for a removed line, and after it otherwise. Unknown when a change was worked out from the
    /// call.
    pub(crate) number: Option<u32>,
    pub(crate) text: String,
    /// By byte range, in order. They're marked only to be drawn, by `rows::tools::marks`.
    pub(crate) changed: Vec<Range<usize>>,
}

/// Sections are shown apart, with a gap between them.
pub(crate) type Section = Vec<NumberedLine>;

impl NumberedLine {
    pub(crate) fn new(mark: Mark, number: Option<u32>, text: &str) -> Self {
        Self { mark, number, text: text.to_string(), changed: Vec::new() }
    }

    pub(crate) fn same(number: u32, text: &str) -> Self {
        Self::new(Mark::Same, Some(number), text)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Counts {
    pub(crate) added: usize,
    pub(crate) removed: usize,
}

impl std::iter::Sum for Counts {
    fn sum<I: Iterator<Item = Self>>(counts: I) -> Self {
        counts
            .fold(Self::default(), |all, one| Self { added: all.added + one.added, removed: all.removed + one.removed })
    }
}

impl Counts {
    pub(crate) fn of(marks: impl IntoIterator<Item = Mark>) -> Self {
        let mut counts = Self::default();
        for mark in marks {
            match mark {
                Mark::Added => counts.added += 1,
                Mark::Removed => counts.removed += 1,
                Mark::Same => {}
            }
        }
        counts
    }
}
