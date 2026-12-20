use super::layout::{At, Length, Sizing};
use super::node::{BoxKind, Boxed, Node};
use super::status::Status;
use crate::id::Id;
use crate::refusal::Place;

/// Its parts are drawn where they're written: one under another, unless they're in an [`Arranged`] row, column or grid,
/// or placed at a point. Its rail is drawn from them: To decide from its questions, and Decided from its decisions, so
/// the rail can't disagree with the board.
#[derive(Clone, Debug)]
pub(crate) struct Board {
    pub title: String,
    pub status: Status,
    /// What it's for, in a sentence under its title.
    pub says: Option<Said>,
    pub parts: Vec<Part>,
}

#[derive(Clone, Debug)]
pub(crate) enum Part {
    Section(Section),
    Question(Question),
    /// Written straight in the board, it's drawn beside what holds what it's pinned to. Written in an [`Arranged`], or
    /// placed at a point, it's drawn there.
    Note(Note),
    Decided(Decided),
    /// Where the rail goes. A board without one has it at the top right of its column.
    Rail(Rail),
    Arranged(Arranged),
}

impl Part {
    /// Whether it's a section, or an arrangement with one in it.
    pub(crate) fn holds_a_section(&self) -> bool {
        match self {
            Part::Section(_) => true,
            Part::Arranged(arranged) => arranged.parts.iter().any(Part::holds_a_section),
            Part::Question(_) | Part::Note(_) | Part::Decided(_) | Part::Rail(_) => false,
        }
    }
}

/// Words the board says, wrapped at a width, which the board sets unless the author does.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Said {
    pub words: String,
    /// `None` is the width its part sets, such as a note's 240pt.
    pub width: Option<Length>,
}

impl Said {
    pub(crate) fn new(words: impl Into<String>) -> Self {
        Said { words: words.into(), width: None }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Section {
    pub id: Option<Id>,
    pub title: String,
    /// What it's for, in a sentence under its heading.
    pub says: Option<Said>,
    pub content: Vec<Node>,
    pub sizing: Sizing,
}

/// An open question, set out as a board is, with its options at their true size. Once it's decided it's taken off the
/// board, leaving a [`Decided`] line.
#[derive(Clone, Debug)]
pub(crate) struct Question {
    pub id: Id,
    pub title: String,
    /// What it's between.
    pub says: Option<Said>,
    /// What the options are judged against, such as how it is now.
    pub content: Vec<Node>,
    pub options: Vec<Choice>,
    /// How its options are set out: one under another unless it says.
    pub arrange: Arrange,
    /// `None` is refused by the check, as is one that names no option.
    pub recommend: Option<Recommend>,
    pub sizing: Sizing,
}

/// How a question's options are set out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Arrange {
    #[default]
    Stack,
    Across,
    /// In rows of this many.
    Grid(u16),
}

/// One of a question's options, which a board writes `option`.
#[derive(Clone, Debug)]
pub(crate) struct Choice {
    pub id: Id,
    pub title: String,
    pub content: Vec<Node>,
    /// What choosing it costs. `None` is refused by the check.
    pub cost: Option<Said>,
    pub sizing: Sizing,
}

#[derive(Clone, Debug)]
pub(crate) struct Recommend {
    /// The option's ID.
    pub option: Id,
    pub why: Said,
}

#[derive(Clone, Debug)]
pub(crate) struct Note {
    pub id: Option<Id>,
    /// What it's pinned to.
    pub on: Id,
    pub words: Said,
    /// Placed at a point of what it's in, rather than in the flow.
    pub at: Option<At>,
    /// Where it was written, since it needn't have an ID for a refusal to name it by.
    pub written: Place,
}

/// To decide and Decided, wherever the board puts them.
#[derive(Clone, Debug)]
pub(crate) struct Rail {
    pub sizing: Sizing,
    pub written: Place,
}

/// A column, a row or a grid of the board's parts, set out as a layout box sets out what it holds.
#[derive(Clone, Debug)]
pub(crate) struct Arranged {
    /// How it lays them out and looks, holding nothing itself: its parts are `parts`.
    pub frame: Boxed,
    pub parts: Vec<Part>,
}

impl Arranged {
    pub(crate) fn kind(&self) -> BoxKind {
        self.frame.kind
    }
}

/// An entry of the Decided log.
#[derive(Clone, Debug)]
pub(crate) struct Decided {
    /// What was decided, such as the question's name.
    pub name: Option<String>,
    /// The choice and why.
    pub words: String,
    /// When and where it was decided, as it was written, such as `2026-11-30, from pictures`.
    pub when: String,
}
