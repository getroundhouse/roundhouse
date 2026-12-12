//! A board's outline put together into the tree that's drawn, refusing a part where it can't be. Then the check every
//! board passes, with each problem placed where its part was written.

use std::collections::HashMap;

use super::part::{Part, What};
use super::parts::Board;
use crate::id::Id;
use crate::model::{
    self, About, Arranged, BoxKind, Choice, For, Group, Node, Note, Question, Rail, Recommend, Said, Screen, Section,
    Status, check, purpose,
};
use crate::refusal::{Place, Problem, Refusal};
use crate::screens::Screens;

const IN_A_BOARD: &[&str] =
    &["says", "section", "question", "note", "decided", "rail", "stack", "across", "grid", "panel"];
const IN_AN_ARRANGEMENT: &[&str] =
    &["section", "question", "note", "decided", "rail", "stack", "across", "grid", "panel"];
const CONTENT: &[&str] = &[
    "says", "part", "screen", "stack", "across", "grid", "panel", "each", "text", "icon", "shape", "mark", "frame",
    "holder", "words", "note",
];
const IN_A_QUESTION: &[&str] = &["says", "option", "recommend", "what the options are judged against"];
const IN_AN_OPTION: &[&str] = &["cost", "what shows it"];

impl Board {
    /// The board it says, or every refusal of it, both of how it's written and of the board it says, whose screens
    /// are each one of `screens`.
    pub(crate) fn built(self, screens: &Screens) -> Result<model::Board, Vec<Refusal>> {
        let at = self.at;
        let (board, mut assembly) = self.assembled();
        for (about, problem) in check(&board, &screens.names()) {
            let at = match about {
                About::Element(id) => assembly.places.get(&id).copied().unwrap_or(at),
                About::Written(at) => at,
            };
            assembly.refused.push(Refusal { at, problem });
        }
        // What `each` makes again for each value is wrong in the same place each time, and said once.
        let mut said: Vec<Refusal> = Vec::new();
        for refusal in assembly.refused {
            if !said.contains(&refusal) {
                said.push(refusal);
            }
        }
        if said.is_empty() { Ok(board) } else { Err(said) }
    }

    /// The board it says, whatever is refused of it, which is nothing for a board that passed the check.
    pub(crate) fn passed(self) -> model::Board {
        self.assembled().0
    }

    fn assembled(self) -> (model::Board, Assembly) {
        let ready = self.status == Status::Ready;
        let mut assembly = Assembly { refused: self.refused, places: HashMap::new(), ready };
        let mut says: Option<Said> = None;
        let mut parts = Vec::new();
        for (index, part) in self.parts.into_iter().enumerate() {
            match assembly.taken(part) {
                (What::Says(words), _) if index == 0 => says = Some(words),
                (what, at) => parts.extend(assembly.part(what, at, "board", IN_A_BOARD)),
            }
        }
        (model::Board { title: self.title, status: self.status, says, parts }, assembly)
    }
}

struct Assembly {
    refused: Vec<Refusal>,
    /// Where each ID was given, so a refusal of the board as a whole says where to look.
    places: HashMap<Id, Place>,
    /// Whether the board is ready, which keeps no Decided log.
    ready: bool,
}

impl Assembly {
    /// What the part is and where it was written, with what was refused of it kept.
    fn taken(&mut self, part: Part) -> (What, Place) {
        self.refused.extend(part.refused);
        (part.what, part.at)
    }

    fn placed(&mut self, id: Option<&Id>, at: Place) {
        if let Some(id) = id {
            self.places.entry(id.clone()).or_insert(at);
        }
    }

    fn misplaced(&mut self, what: &What, at: Place, within: &'static str, allowed: &'static [&'static str]) {
        self.refused.push(Refusal { at, problem: Problem::NotAllowedHere { part: what.name(), within, allowed } });
    }

    /// One of the board's parts, or of a row, column or grid of them.
    #[expect(clippy::wildcard_enum_match_arm, reason = "anything else is refused where it's written")]
    fn part(
        &mut self,
        what: What,
        at: Place,
        within: &'static str,
        allowed: &'static [&'static str],
    ) -> Option<model::Part> {
        match what {
            What::Section { id, title, children, sizing } => {
                self.placed(id.as_ref(), at);
                let (says, content) = purpose(self.content(children, "section"));
                Some(model::Part::Section(Section { id, title, says, content, sizing }))
            }
            What::Question { id, title, children, arrange, sizing } => {
                let id = id?;
                Some(model::Part::Question(self.question(id, title, children, arrange, sizing, at)))
            }
            What::Note { id, on, words, at: point } => {
                self.placed(id.as_ref(), at);
                Some(model::Part::Note(Note { id, on: on?, words, at: point, written: at }))
            }
            What::Decided(decided) => {
                if self.ready {
                    self.refused.push(Refusal { at, problem: Problem::DecidedOnAReadyBoard });
                }
                Some(model::Part::Decided(decided))
            }
            What::Rail(sizing) => Some(model::Part::Rail(Rail { sizing, written: at })),
            What::Box { boxed, children } if !matches!(boxed.kind, BoxKind::Each { .. }) => {
                self.placed(boxed.id.as_ref(), at);
                let name = boxed.kind.name();
                let parts: Vec<model::Part> = children
                    .into_iter()
                    .filter_map(|child| {
                        let (what, at) = self.taken(child);
                        self.part(what, at, name, IN_AN_ARRANGEMENT)
                    })
                    .collect();
                let side_by_side = matches!(boxed.kind, BoxKind::Across)
                    || matches!(boxed.kind, BoxKind::Grid(columns) if columns > 1);
                if side_by_side && parts.iter().filter(|part| holds_a_section(part)).count() > 1 {
                    self.refused.push(Refusal { at, problem: Problem::SectionsSideBySide { within: name } });
                }
                Some(model::Part::Arranged(Arranged { frame: boxed, parts }))
            }
            other => {
                self.misplaced(&other, at, within, allowed);
                None
            }
        }
    }

    fn content(&mut self, parts: Vec<Part>, within: &'static str) -> Vec<Node> {
        parts.into_iter().filter_map(|part| self.node(part, within)).collect()
    }

    fn node(&mut self, part: Part, within: &'static str) -> Option<Node> {
        let (what, at) = self.taken(part);
        let name = what.name();
        let node = match what {
            What::Says(words) => Node::Says(words),
            What::Group { id, title, children, sizing } => {
                let (says, content) = purpose(self.content(children, "part"));
                Node::Group(Group { id, title, says, content, sizing })
            }
            What::Screen { id, name, drawn, cut, rings } => {
                Node::Screen(Screen { id, name, drawn, cut, rings, written: at })
            }
            What::Box { mut boxed, children } => {
                boxed.children = self.content(children, name);
                Node::Box(boxed)
            }
            What::Text(text) => Node::Text(text),
            What::Icon(icon) => Node::Icon(icon),
            What::Shape(shape) => Node::Shape(shape),
            What::Mark(mark) => Node::Mark(mark),
            What::Words(words) => Node::Words(words),
            What::Frame { component, children, .. } => {
                let mut component = component?;
                component.children = self.content(children, name);
                Node::Component(component)
            }
            What::Note { id, on, words, at: point } => Node::Note(Note { id, on: on?, words, at: point, written: at }),
            What::For { names, scopes, children } => {
                Node::For(For { names, scopes, content: self.content(children, "each") })
            }
            other @ (What::Section { .. }
            | What::Question { .. }
            | What::Choice { .. }
            | What::Cost(_)
            | What::Recommend { .. }
            | What::Decided(_)
            | What::Rail(_)) => {
                self.misplaced(&other, at, within, CONTENT);
                return None;
            }
        };
        self.placed(node.id(), at);
        Some(node)
    }

    fn question(
        &mut self,
        id: Id,
        title: String,
        children: Vec<Part>,
        arrange: model::Arrange,
        sizing: model::Sizing,
        at: Place,
    ) -> Question {
        self.placed(Some(&id), at);
        let (mut options, mut recommend, mut nodes) = (Vec::new(), None, Vec::new());
        for child in children {
            let (what, at) = self.taken(child);
            match what {
                What::Choice { id, title, children, sizing } => {
                    options.extend(id.map(|id| self.choice(id, title, children, sizing, at)));
                }
                What::Recommend { option, .. } if recommend.is_some() && option.is_some() => {
                    let problem = Problem::TwoRecommendations { question: id.clone() };
                    self.refused.push(Refusal { at, problem });
                }
                What::Recommend { option, why } => recommend = option.map(|option| Recommend { option, why }),
                What::Cost(_) | What::Section { .. } | What::Question { .. } | What::Decided(_) | What::Rail(_) => {
                    self.misplaced(&what, at, "question", IN_A_QUESTION);
                }
                other @ (What::Says(_)
                | What::Group { .. }
                | What::Screen { .. }
                | What::Box { .. }
                | What::Text(_)
                | What::Icon(_)
                | What::Shape(_)
                | What::Mark(_)
                | What::Words(_)
                | What::Note { .. }
                | What::Frame { .. }
                | What::For { .. }) => {
                    nodes.extend(self.node(Part { at, what: other, refused: Vec::new() }, "question"));
                }
            }
        }
        let (says, content) = purpose(nodes);
        Question { id, title, says, content, options, arrange, recommend, sizing }
    }

    #[expect(clippy::wildcard_enum_match_arm, reason = "anything else an option holds is what shows it")]
    fn choice(&mut self, id: Id, title: String, children: Vec<Part>, sizing: model::Sizing, at: Place) -> Choice {
        self.placed(Some(&id), at);
        let (mut cost, mut content) = (None, Vec::new());
        for child in children {
            let (what, at) = self.taken(child);
            match what {
                What::Cost(words) => cost = Some(words),
                What::Choice { .. } | What::Recommend { .. } => self.misplaced(&what, at, "option", IN_AN_OPTION),
                other => content.extend(self.node(Part { at, what: other, refused: Vec::new() }, "option")),
            }
        }
        Choice { id, title, content, cost, sizing }
    }
}

/// Whether a part is a section, or an arrangement with one in it.
fn holds_a_section(part: &model::Part) -> bool {
    match part {
        model::Part::Section(_) => true,
        model::Part::Arranged(arranged) => arranged.parts.iter().any(holds_a_section),
        model::Part::Question(_) | model::Part::Note(_) | model::Part::Decided(_) | model::Part::Rail(_) => false,
    }
}
