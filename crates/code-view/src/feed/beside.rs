use std::ops::Range;

use super::Numbers;

/// What's shown beside a text, each part by the text's lines, numbered from 0, or its bytes. It's plain data, so a
/// host can make it off the main thread with the text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Feed {
    pub numbers: Numbers,
    /// In order of their lines. A line with none isn't here.
    pub tints: Vec<(usize, Tint)>,
    /// Words tinted more strongly, by their bytes in the text, in order and apart.
    pub words: Vec<(Range<usize>, Change)>,
    /// In order of where they are.
    pub between: Vec<Between>,
    /// A key for each line, which says which line it is as the lines change, so lines shown again are matched by it
    /// rather than by their text. None for a host that doesn't tell its lines apart, whose lines are matched by their
    /// text.
    pub keys: Vec<u64>,
}

/// How a line or a word changed, which its tint and its sign say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Added,
    Removed,
}

/// The colour a whole line is tinted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tint {
    Changed(Change),
    /// What the host is doing something with, such as the line a comment is being written on. A control the host
    /// gives for a line shows on it.
    Marked,
    /// A line drawn as filler rows are, standing in for one beside it that it hasn't, where the side has no lines to
    /// put the rows beside, as the old side of an added file has none.
    Filler,
}

/// Rows between two lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Between {
    pub at: At,
    pub rows: Rows,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
    Above(usize),
    Below(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rows {
    /// What the host draws, which it's asked for by `key`. Side by side, each side has the rows with that key, and
    /// they're drawn once across both. A key is for what's drawn, so what's drawn with another look has another key,
    /// and is measured again.
    Drawn { key: u64, height: Height },
    /// Blank rows that stand in for lines shown beside, filled as a surface set in.
    Filler(usize),
}

/// Rows are whole lines tall, since the editor lays out its text by line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Height {
    Lines(usize),
    /// As many lines as what's drawn needs at the view's width, measured as it's drawn.
    Content,
}
