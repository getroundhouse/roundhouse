use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mark {
    Same,
    Removed,
    Added,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct NumberedLine {
    pub mark: Mark,
    /// Before the change for a removed line, and after it otherwise. Unknown when a change was worked out from the
    /// call.
    pub number: Option<u32>,
    pub text: String,
    /// By byte range, in order. They're marked only to be drawn, by `rows::tools::marks`.
    pub changed: Vec<Range<usize>>,
}

/// Sections are shown apart, with a gap between them.
pub type Section = Vec<NumberedLine>;

impl NumberedLine {
    pub fn new(mark: Mark, number: Option<u32>, text: &str) -> Self {
        Self { mark, number, text: text.to_string(), changed: Vec::new() }
    }

    pub fn same(number: u32, text: &str) -> Self {
        Self::new(Mark::Same, Some(number), text)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub added: usize,
    pub removed: usize,
}

impl std::iter::Sum for Counts {
    fn sum<I: Iterator<Item = Self>>(counts: I) -> Self {
        counts
            .fold(Self::default(), |all, one| Self { added: all.added + one.added, removed: all.removed + one.removed })
    }
}

impl Counts {
    pub fn of(marks: impl IntoIterator<Item = Mark>) -> Self {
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

/// More than a block is for. Past this, the rest of a file is left to the diff and the editor.
pub const SHOWN_LINES: usize = 300;

pub fn shown_text(sections: &[Section]) -> String {
    let lines = sections.iter().flatten().take(SHOWN_LINES);
    lines.map(|line| line.text.as_str()).collect::<Vec<_>>().join("\n")
}

pub fn rows_text(lines: &[NumberedLine]) -> String {
    lines.iter().map(|line| line.text.as_str()).collect::<Vec<_>>().join("\n")
}
