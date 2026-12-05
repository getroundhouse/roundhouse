//! The board's own parts, each a function named for what it is.

use std::panic::Location;
use std::path::Path;

use design::Status;

use super::part::{Part, What, here, id_of};
use crate::id::Id;
use crate::model::{Arrange, Decided, Picture, Said, Sizing};
use crate::refusal::{Place, Problem, Refusal};

/// A board, which its file's function returns: `board("Workspace row").of([…])`. It holds a `says` first, then
/// sections, questions, notes and decisions.
pub struct Board {
    pub(super) at: Place,
    pub(super) title: String,
    pub(super) status: Status,
    pub(super) parts: Vec<Part>,
    pub(super) refused: Vec<Refusal>,
}

#[track_caller]
pub fn board(title: impl Into<String>) -> Board {
    Board { at: here(), title: title.into(), status: Status::Exploring, parts: Vec::new(), refused: Vec::new() }
}

impl Board {
    /// `Exploring` unless it's given another.
    #[must_use]
    pub fn status(mut self, status: Status) -> Self {
        self.status = status;
        self
    }

    #[must_use]
    pub fn of<const N: usize>(mut self, parts: [Part; N]) -> Self {
        self.parts.extend(parts);
        self
    }
}

/// One sentence of what the board, a section, a part or a question is for, first in what it holds.
#[track_caller]
pub fn says(words: impl Into<String>) -> Part {
    Part::new(What::Says(Said::new(words)))
}

#[track_caller]
pub fn section(title: impl Into<String>) -> Part {
    Part::new(What::Section { id: None, title: title.into(), children: Vec::new(), sizing: Sizing::default() })
}

/// A part of a section, under its own heading.
#[track_caller]
pub fn part(title: impl Into<String>) -> Part {
    Part::new(What::Group { id: None, title: title.into(), children: Vec::new(), sizing: Sizing::default() })
}

/// A picture of how it is now, found from the board's file, set at its true size, half its width in pixels.
#[track_caller]
pub fn picture(src: &str) -> Part {
    let file = Location::caller().file();
    let path = Path::new(file).parent().unwrap_or(Path::new(".")).join(src);
    let mut drawn = Part::new(What::Picture { id: None, picture: None });
    match image::image_dimensions(&path) {
        Ok((width, height)) => {
            drawn.what = What::Picture {
                id: None,
                picture: Some(Picture { id: None, named: src.to_string(), path, width, height }),
            };
        }
        Err(error) => drawn.refuse(Problem::NoPicture { src: src.to_string(), why: error.to_string() }),
    }
    drawn
}

/// An open question, which holds a `says`, what the options are judged against, two to four options and one
/// `recommend`.
#[track_caller]
pub fn question(id: &str, title: impl Into<String>) -> Part {
    let mut refused = Vec::new();
    let id = id_of(id, "question", &mut refused);
    let what = What::Question {
        id,
        title: title.into(),
        children: Vec::new(),
        arrange: Arrange::Stack,
        sizing: Sizing::default(),
    };
    Part { refused, ..Part::new(what) }
}

/// One of a question's options, holding what shows it and one `cost`.
#[track_caller]
pub fn option(id: &str, title: impl Into<String>) -> Part {
    let mut refused = Vec::new();
    let id = id_of(id, "option", &mut refused);
    Part {
        refused,
        ..Part::new(What::Choice { id, title: title.into(), children: Vec::new(), sizing: Sizing::default() })
    }
}

/// What choosing an option costs, in a sentence or two.
#[track_caller]
pub fn cost(words: impl Into<String>) -> Part {
    Part::new(What::Cost(Said::new(words)))
}

/// The option recommended, by its ID, and why.
#[track_caller]
pub fn recommend(option: &str, why: impl Into<String>) -> Part {
    let mut refused = Vec::new();
    let option = id_of(option, "recommend", &mut refused);
    Part { refused, ..Part::new(What::Recommend { option, why: Said::new(why) }) }
}

/// A note pinned to what has the ID `on`. Written straight in the board, it's drawn beside what holds what it's pinned
/// to, and anywhere else, where it's written.
#[track_caller]
pub fn note(on: &str, words: impl Into<String>) -> Part {
    let mut refused = Vec::new();
    let on = id_of(on, "note", &mut refused);
    Part { refused, ..Part::new(What::Note { id: None, on, words: Said::new(words), at: None }) }
}

/// To decide and Decided, where it's written. A board without one has it at the top right of its column.
#[track_caller]
pub fn rail() -> Part {
    Part::new(What::Rail(Sizing::default()))
}

/// A part made by a helper, used once of many: the ID `id` goes before each ID in it, and each it names, as
/// `euston.row`, so no two uses share one, and a note can be pinned to one.
#[track_caller]
pub fn reuse(id: &str, mut part: Part) -> Part {
    match Id::new(id) {
        Ok(_) => part.prefixed(&format!("{id}.")),
        Err(_) => part.refuse(Problem::NotAnId { given_to: "reuse", value: id.to_string() }),
    }
    part
}

/// An entry of the Decided log: when and where it was decided, such as `2026-11-30, from pictures`, and the choice
/// and why. `.name("…")` says what was decided.
#[track_caller]
pub fn decided(when: impl Into<String>, words: impl Into<String>) -> Part {
    Part::new(What::Decided(Decided { name: None, words: words.into(), when: when.into() }))
}
