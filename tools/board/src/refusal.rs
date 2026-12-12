use std::fmt;
use std::path::Path;

use crate::id::Id;
use crate::outline::Code;

/// What a board is refused for, and where in its file, so whoever wrote it can fix it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub at: Place,
    pub problem: Problem,
}

/// Counting from 1, as an editor does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub line: u32,
    pub column: u32,
}

/// Each names the board's parts as a board writes them, such as `cost(…)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// A part where it can't be, such as an option in a section.
    NotAllowedHere {
        part: &'static str,
        within: &'static str,
        allowed: &'static [&'static str],
    },
    /// `given_to` is the part or the method the ID was given to, such as `frame` or `.id`.
    NotAnId {
        given_to: &'static str,
        value: String,
    },
    NoRecommendation {
        question: Id,
    },
    TwoRecommendations {
        question: Id,
    },
    OptionsOutOfRange {
        question: Id,
        options: usize,
    },
    NoCost {
        option: Id,
    },
    /// Each option shows one `each`, and this one's values aren't the first option's, so the options can't be the
    /// columns of one grid.
    OptionForOtherValues {
        option: Id,
        values: Vec<String>,
        first: Vec<String>,
    },
    /// A `screen(…)` names a screen the gallery has no approved image of.
    NoSuchScreen {
        name: String,
        nearest: Vec<String>,
    },
    /// A screen cut to a box with no width or no height.
    EmptyCut,
    /// A screen cut to a box that runs past it. `size` is the screen's, in points, such as `880 by 377.5`.
    CutPastScreen {
        name: String,
        size: String,
    },
    /// A ring round a box with no width or no height.
    EmptyRing,
    /// A ring that runs past what its screen shows. `size` is what's shown, in points.
    RingPastScreen {
        name: String,
        size: String,
    },
    /// A screen of another app than the desktop's is shown in its window, or from a build, which only the desktop's
    /// gallery draws.
    OnlyTheDesktops {
        name: String,
    },
    DuplicateId(Id),
    /// A part names an ID, as a note does, that nothing on the board has. `named_by` is the part, such as `note`.
    NothingWithId {
        named_by: &'static str,
        id: Id,
        nearest: Vec<String>,
    },
    /// A note is pinned to another note, which isn't drawn in a section or a question.
    NotPinnable {
        on: Id,
    },
    /// A width or a height that's no whole number of points more than none.
    NoLength {
        method: &'static str,
    },
    /// A method given to a part that doesn't take it, such as `.gap` to a text.
    NotFor {
        method: &'static str,
        part: &'static str,
        goes_on: &'static [&'static str],
    },
    /// A board with more than one rail.
    TwoRails,
    /// An entry of the Decided log on a ready board, whose issue keeps the record instead.
    DecidedOnAReadyBoard,
    /// A grid of no columns.
    NoColumns,
    /// Sections side by side, in an `across` or a grid of more than one column, though each has the board's width.
    SectionsSideBySide {
        within: &'static str,
    },
    /// A component given what it can't be drawn with, such as lines on a small chip, as `look` says it.
    CantDraw {
        component: &'static str,
        why: String,
    },
    /// What a board's file can't have, such as a `let`.
    Code(Code),
}

impl Refusal {
    /// As `file:line:column: what's wrong`, which editors and agents follow.
    pub fn in_file<'a>(&'a self, file: &'a Path) -> impl fmt::Display + 'a {
        InFile { refusal: self, file }
    }
}

struct InFile<'a> {
    refusal: &'a Refusal,
    file: &'a Path,
}

impl fmt::Display for InFile<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Refusal { at: Place { line, column }, problem } = self.refusal;
        write!(f, "{}:{line}:{column}: {problem}", self.file.display())
    }
}

impl fmt::Display for Problem {
    #[expect(clippy::too_many_lines, reason = "a flat match, each arm the one message of its refusal")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Problem::NotAllowedHere { part, within, allowed } => {
                write!(f, "`{part}(…)` can't be in `{within}(…)`, which holds {}", listed(allowed))
            }
            Problem::NotAnId { given_to, value } => {
                write!(f, "`{given_to}(…)` takes an ID, of letters, digits, `-`, `_` and `.`, not `{value}`")
            }
            Problem::NoRecommendation { question } => write!(
                f,
                "question {question} needs a `recommend(\"…\", \"…\")` naming the option it recommends, and why"
            ),
            Problem::TwoRecommendations { question } => {
                write!(f, "question {question} has two `recommend(…)`, and has one")
            }
            Problem::OptionsOutOfRange { question, options } => {
                write!(f, "question {question} has {options} options, and has two to four")
            }
            Problem::NoCost { option } => {
                write!(f, "option {option} needs a `cost(\"…\")` saying what choosing it costs")
            }
            Problem::OptionForOtherValues { option, values, first } => write!(
                f,
                "option {option} shows `each` for {}, where the first option shows it for {}. Options that each show \
                 `each` are a grid's columns, so they show it for the same values",
                listed(values),
                listed(first)
            ),
            Problem::NoSuchScreen { name, nearest } => {
                write!(f, "`screen(…)` names `{name}`, and the gallery has no screen of that name")?;
                if nearest.is_empty() { Ok(()) } else { write!(f, ". Did you mean {}?", listed(nearest)) }
            }
            Problem::EmptyCut => write!(f, "`.cut(…)` takes a width and a height of more than 0 points"),
            Problem::CutPastScreen { name, size } => {
                write!(f, "`.cut(…)` runs past the screen `{name}`, which is {size} points")
            }
            Problem::EmptyRing => write!(f, "`.ring(…)` takes a width and a height of more than 0 points"),
            Problem::RingPastScreen { name, size } => {
                write!(f, "`.ring(…)` runs past what's shown of the screen `{name}`, which is {size} points")
            }
            Problem::OnlyTheDesktops { name } => write!(
                f,
                "`.window()` and `.built(…)` are for the desktop app's screens, which its gallery draws, and `{name}` \
                 isn't one"
            ),
            Problem::DuplicateId(id) => write!(
                f,
                "two elements have the ID {id}. Where they're in a helper called twice, give each call its own ID with \
                 `reuse(\"…\", …)`, which puts it before the IDs in it"
            ),
            Problem::NothingWithId { named_by, id, nearest } => {
                write!(f, "`{named_by}(…)` names {id}, which nothing here has")?;
                if nearest.is_empty() { Ok(()) } else { write!(f, ". Did you mean {}?", listed(nearest)) }
            }
            Problem::NotPinnable { on } => {
                write!(f, "a note is pinned to {on}, another note, and is pinned to something in a section or question")
            }
            Problem::NoLength { method } => write!(f, "`.{method}(…)` takes a whole number of points more than 0"),
            Problem::NotFor { method, part, goes_on } => {
                write!(f, "`.{method}(…)` doesn't go on `{part}(…)`. It goes on {}", listed(goes_on))
            }
            Problem::TwoRails => write!(f, "a board has one rail, and this is a second"),
            Problem::DecidedOnAReadyBoard => write!(
                f,
                "a ready board has no Decided log, since its issue keeps the record. Copy this entry to the issue, \
                 and take it off the board"
            ),
            Problem::NoColumns => write!(f, "a grid has at least one column"),
            Problem::SectionsSideBySide { within } => write!(
                f,
                "`{within}(…)` sets sections side by side, and a section has the board's width, with its name in a \
                 column at its left. Put them one under another"
            ),
            Problem::CantDraw { component, why } => write!(f, "this {component} can't be drawn: {why}"),
            Problem::Code(code) => code.fmt(f),
        }
    }
}

pub(crate) fn listed(names: &[impl fmt::Display]) -> String {
    names.iter().map(|name| format!("`{name}`")).collect::<Vec<_>>().join(", ")
}
