use std::panic::Location;

use crate::id::Id;
use crate::model::{
    Arrange, At, Boxed, Component, Cut, Decided, Drawn, Icon, Mark, Said, Scope, Shape, Sizing, Text, TextStyle,
};
use crate::refusal::{Place, Problem, Refusal};

/// One part of a board, any of them, so the parts a part holds can be written as one array, `.of([…])`. Where it was
/// written is kept, so a refusal of it says where to look.
pub struct Part {
    pub(super) at: Place,
    pub(super) what: What,
    /// What was refused as it was written, such as a method given to a part that doesn't take it.
    pub(super) refused: Vec<Refusal>,
}

/// What a part is. An ID that isn't one is `None`, once it's refused.
pub(super) enum What {
    Says(Said),
    Section {
        id: Option<Id>,
        title: String,
        children: Vec<Part>,
        sizing: Sizing,
    },
    /// A part of a section, with its own heading, which a board writes `part`.
    Group {
        id: Option<Id>,
        title: String,
        children: Vec<Part>,
        sizing: Sizing,
    },
    /// One of the gallery's screens, by its name.
    Screen {
        id: Option<Id>,
        name: String,
        drawn: Drawn,
        cut: Option<Cut>,
        rings: Vec<Cut>,
    },
    Question {
        id: Option<Id>,
        title: String,
        children: Vec<Part>,
        arrange: Arrange,
        sizing: Sizing,
    },
    Choice {
        id: Option<Id>,
        title: String,
        children: Vec<Part>,
        sizing: Sizing,
    },
    Cost(Said),
    Recommend {
        option: Option<Id>,
        why: Said,
    },
    Note {
        id: Option<Id>,
        on: Option<Id>,
        words: Said,
        at: Option<At>,
    },
    Decided(Decided),
    Rail(Sizing),
    /// A draft's box in what a part shows, or, written straight in the board or in another, a row, a column or a grid
    /// of the board's parts.
    Box {
        boxed: Boxed,
        children: Vec<Part>,
    },
    Text(Text),
    Icon(Icon),
    Shape(Shape),
    Mark(Mark),
    Words(String),
    /// A real component, which holds what's in it only when `holds`.
    Frame {
        component: Option<Component>,
        holds: bool,
        children: Vec<Part>,
    },
    /// What `each` draws, made for one value of each of its lists, which `names` are.
    For {
        names: Vec<String>,
        scopes: Vec<Scope>,
        children: Vec<Part>,
    },
}

impl What {
    /// As it's written, such as `stack`.
    pub(super) fn name(&self) -> &'static str {
        match self {
            What::Says(_) => "says",
            What::Section { .. } => "section",
            What::Group { .. } => "part",
            What::Screen { .. } => "screen",
            What::Question { .. } => "question",
            What::Choice { .. } => "option",
            What::Cost(_) => "cost",
            What::Recommend { .. } => "recommend",
            What::Note { .. } => "note",
            What::Decided(_) => "decided",
            What::Rail(_) => "rail",
            What::Box { boxed, .. } => boxed.kind.name(),
            What::Text(_) => "text",
            What::Icon(_) => "icon",
            What::Shape(_) => "shape",
            What::Mark(_) => "mark",
            What::Words(_) => "words",
            What::Frame { holds: true, .. } => "holder",
            What::Frame { holds: false, .. } => "frame",
            What::For { .. } => "each",
        }
    }

    /// What it holds, for those that hold others.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "only sections, parts, questions, options, boxes and components hold"
    )]
    pub(super) fn held(&mut self) -> Option<&mut Vec<Part>> {
        match self {
            What::Section { children, .. }
            | What::Group { children, .. }
            | What::Question { children, .. }
            | What::Choice { children, .. }
            | What::Box { children, .. }
            | What::Frame { holds: true, children, .. }
            | What::For { children, .. } => Some(children),
            _ => None,
        }
    }

    /// Where its ID goes, for those that take one after they're made. A question's, an option's and a component's is
    /// its first argument.
    #[expect(clippy::wildcard_enum_match_arm, reason = "only those an ID is optional for take `.id(…)`")]
    pub(super) fn id_slot(&mut self) -> Option<&mut Option<Id>> {
        match self {
            What::Section { id, .. } | What::Group { id, .. } | What::Note { id, .. } | What::Screen { id, .. } => {
                Some(id)
            }
            What::Box { boxed, .. } => Some(&mut boxed.id),
            What::Text(text) => Some(&mut text.id),
            What::Icon(icon) => Some(&mut icon.id),
            What::Shape(shape) => Some(&mut shape.id),
            What::Mark(mark) => Some(&mut mark.id),
            _ => None,
        }
    }

    /// How big it is and where it's placed, for those that have a size.
    #[expect(clippy::wildcard_enum_match_arm, reason = "only these have a width and a height")]
    pub(super) fn sizing(&mut self) -> Option<&mut Sizing> {
        match self {
            What::Box { boxed, .. } => Some(&mut boxed.sizing),
            What::Text(text) => Some(&mut text.sizing),
            What::Section { sizing, .. }
            | What::Group { sizing, .. }
            | What::Question { sizing, .. }
            | What::Choice { sizing, .. }
            | What::Rail(sizing) => Some(sizing),
            _ => None,
        }
    }

    /// The sentence it says, which wraps at a width, for a `says`, a cost, a recommendation and a note.
    #[expect(clippy::wildcard_enum_match_arm, reason = "only these are a sentence")]
    pub(super) fn said(&mut self) -> Option<&mut Said> {
        match self {
            What::Says(said)
            | What::Cost(said)
            | What::Recommend { why: said, .. }
            | What::Note { words: said, .. } => Some(said),
            _ => None,
        }
    }

    /// How its words are set, which a box passes to what it holds.
    #[expect(clippy::wildcard_enum_match_arm, reason = "only a box and a text set words")]
    pub(super) fn style(&mut self) -> Option<&mut TextStyle> {
        match self {
            What::Box { boxed, .. } => Some(&mut boxed.text),
            What::Text(text) => Some(&mut text.style),
            _ => None,
        }
    }
}

impl Part {
    #[track_caller]
    pub(super) fn new(what: What) -> Self {
        Part { at: here(), what, refused: Vec::new() }
    }

    /// With `prefix` before each ID it and what it holds give or name.
    pub(super) fn prefixed(&mut self, prefix: &str) {
        let with = |id: &mut Option<Id>| {
            if let Some(given) = id.take() {
                *id = Id::new(format!("{prefix}{given}")).ok();
            }
        };
        match &mut self.what {
            What::Section { id, .. }
            | What::Group { id, .. }
            | What::Screen { id, .. }
            | What::Question { id, .. }
            | What::Choice { id, .. } => with(id),
            What::Recommend { option, .. } => with(option),
            What::Note { id, on, .. } => {
                with(id);
                with(on);
            }
            What::Box { boxed, .. } => with(&mut boxed.id),
            What::Text(text) => with(&mut text.id),
            What::Icon(icon) => with(&mut icon.id),
            What::Shape(shape) => with(&mut shape.id),
            What::Mark(mark) => with(&mut mark.id),
            What::Frame { component: Some(component), .. } => {
                if let Ok(id) = Id::new(format!("{prefix}{}", component.id)) {
                    component.id = id;
                }
            }
            What::Says(_)
            | What::Cost(_)
            | What::Decided(_)
            | What::Rail(_)
            | What::Words(_)
            | What::Frame { component: None, .. }
            | What::For { .. } => {}
        }
        if let Some(held) = self.what.held() {
            for part in held {
                part.prefixed(prefix);
            }
        }
    }

    /// Refuses what's wrong with it where it was written.
    #[track_caller]
    pub(super) fn refuse(&mut self, problem: Problem) {
        self.refused.push(Refusal { at: here(), problem });
    }
}

/// Where the board's file calls what's being made, since everything that makes a part tracks its caller.
#[track_caller]
pub(super) fn here() -> Place {
    let at = Location::caller();
    Place { line: at.line(), column: at.column() }
}

/// An ID as it's given to `given_to`, such as `frame` or `.id`, refused where it was written if it isn't one.
#[track_caller]
pub(super) fn id_of(given: &str, given_to: &'static str, refused: &mut Vec<Refusal>) -> Option<Id> {
    let id = Id::new(given).ok();
    if id.is_none() {
        refused.push(Refusal { at: here(), problem: Problem::NotAnId { given_to, value: given.to_string() } });
    }
    id
}
