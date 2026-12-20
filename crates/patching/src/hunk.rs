/// The hunks of a unified diff of one text, at least one, each changing a line, in order down the text and apart from
/// each other.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Patch {
    pub(crate) hunks: Vec<Hunk>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Hunk {
    /// Where its old side starts in the text the patch was made from, counted in lines from 0. For a hunk with no
    /// lines there, where they'd be.
    pub(crate) old_at: usize,
    pub(crate) lines: Vec<Line>,
}

/// Its text has its line ending, but for the last line of a text that has none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Line {
    pub(crate) kind: Kind,
    pub(crate) text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Same,
    Removed,
    Added,
}

/// The text a patch was made from, or the text it was made to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Old,
    New,
}

impl Hunk {
    /// Its lines that `side` has, in order.
    pub(crate) fn side(&self, side: Side) -> Vec<&str> {
        let on = |kind: Kind| match side {
            Side::Old => kind != Kind::Added,
            Side::New => kind != Kind::Removed,
        };
        self.lines.iter().filter(|line| on(line.kind)).map(|line| line.text.as_str()).collect()
    }

    pub(crate) fn old_end(&self) -> usize {
        self.old_at.saturating_add(self.side(Side::Old).len())
    }

    /// It has no line before its changes, so the start of the text is its context, which [`Patch::read`] takes only at
    /// the first line. It goes only at the start of a text.
    pub(crate) fn starts_the_text(&self) -> bool {
        self.lines.first().is_some_and(|line| line.kind != Kind::Same)
    }

    /// It has no line after its changes, so the end of the text is its context, which [`Patch::read`] takes only as
    /// the last hunk. It goes only at the end of a text.
    pub(crate) fn ends_the_text(&self) -> bool {
        self.lines.last().is_some_and(|line| line.kind != Kind::Same)
    }
}

/// A text's lines, each with its line ending, but for a last line that has none.
pub(crate) fn lines(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}
