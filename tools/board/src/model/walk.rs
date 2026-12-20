use std::fmt;

use super::board::{Arranged, Board, Choice, Note, Part, Question, Rail, Section};
use super::each::options_as_columns;
use super::node::Node;
use crate::id::Id;

/// Anything on a board, by what it is.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Element<'a> {
    Section(&'a Section),
    Question(&'a Question),
    Choice(&'a Choice),
    Note(&'a Note),
    Rail(&'a Rail),
    Arranged(&'a Arranged),
    Node(&'a Node),
}

impl<'a> Element<'a> {
    pub(crate) fn id(self) -> Option<&'a Id> {
        match self {
            Element::Section(section) => section.id.as_ref(),
            Element::Question(question) => Some(&question.id),
            Element::Choice(choice) => Some(&choice.id),
            Element::Note(note) => note.id.as_ref(),
            Element::Arranged(arranged) => arranged.frame.id.as_ref(),
            Element::Rail(_) => None,
            Element::Node(node) => node.id(),
        }
    }

    /// The note it is, wherever it's written.
    pub(crate) fn note(self) -> Option<&'a Note> {
        match self {
            Element::Note(note) | Element::Node(Node::Note(note)) => Some(note),
            Element::Section(_)
            | Element::Question(_)
            | Element::Choice(_)
            | Element::Rail(_)
            | Element::Arranged(_)
            | Element::Node(_) => None,
        }
    }
}

/// One step from an element to one it holds, by its place among them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum Step {
    /// One of the board's parts, or of an arrangement's.
    Part(usize),
    /// One of what a section, a part, a question, an option, a box or a component holds.
    Node(usize),
    /// One of a question's options.
    Option(usize),
    /// The board's status, title and what it's for, which aren't parts.
    Head,
    /// The rail where the board puts it, when the board doesn't.
    Rail,
    /// What a part says of itself, under its title.
    Says,
    /// The column of notes beside what a part holds.
    Notes,
    /// An option's cost.
    Cost,
    /// A question's recommendation.
    Recommend,
    /// The words a text or a sentence sets, inside its box, to tell when they don't fit it.
    Words,
}

/// Where an element is in the board's tree, so its view and what measures it name it alike.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct Address(pub Vec<Step>);

impl Address {
    #[must_use]
    pub(crate) fn then(&self, step: Step) -> Self {
        let mut steps = self.0.clone();
        steps.push(step);
        Address(steps)
    }

    /// Whether it's `other` or holds it.
    pub(crate) fn holds(&self, other: &Address) -> bool {
        other.0.starts_with(&self.0)
    }

    pub(crate) fn parent(&self) -> Option<Address> {
        let (_, parent) = self.0.split_last()?;
        Some(Address(parent.to_vec()))
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let steps: Vec<String> = self
            .0
            .iter()
            .map(|step| match step {
                Step::Part(index) => format!("p{index}"),
                Step::Node(index) => format!("n{index}"),
                Step::Option(index) => format!("o{index}"),
                Step::Head => "head".into(),
                Step::Rail => "rail".into(),
                Step::Says => "says".into(),
                Step::Notes => "notes".into(),
                Step::Cost => "cost".into(),
                Step::Recommend => "recommend".into(),
                Step::Words => "words".into(),
            })
            .collect();
        f.write_str(&steps.join("."))
    }
}

/// An element, where it is, and what holds its content that a note written straight in the board is drawn beside.
#[derive(Clone, Debug)]
pub(crate) struct Walked<'a> {
    pub element: Element<'a>,
    pub address: Address,
    /// The innermost section, part, question or option it's in, or it is.
    pub holder: Option<Address>,
    /// Whether it's written straight in the board, as a note drawn beside what it's pinned to is.
    pub top: bool,
}

/// Every element of the board, in the order it's written, each before what it holds.
pub(crate) fn elements(board: &Board) -> Vec<Walked<'_>> {
    let mut all = Vec::new();
    parts(&board.parts, &Address::default(), true, &mut all);
    all
}

fn parts<'a>(parts_in: &'a [Part], at: &Address, top: bool, all: &mut Vec<Walked<'a>>) {
    for (index, part) in parts_in.iter().enumerate() {
        let address = at.then(Step::Part(index));
        let mut push = |element, holder: Option<Address>| {
            all.push(Walked { element, address: address.clone(), holder, top });
        };
        match part {
            Part::Section(section) => {
                push(Element::Section(section), Some(address.clone()));
                nodes(&section.content, &address, &address, all);
            }
            Part::Question(question) => {
                push(Element::Question(question), Some(address.clone()));
                nodes(&question.content, &address, &address, all);
                // An option that's a grid's column isn't one box, so what's beside it is beside the question.
                let columns = options_as_columns(question).is_some();
                for (index, choice) in question.options.iter().enumerate() {
                    let option = address.then(Step::Option(index));
                    let holder = if columns { address.clone() } else { option.clone() };
                    all.push(Walked {
                        element: Element::Choice(choice),
                        address: option.clone(),
                        holder: Some(holder.clone()),
                        top: false,
                    });
                    nodes(&choice.content, &option, &holder, all);
                }
            }
            Part::Note(note) => push(Element::Note(note), None),
            Part::Rail(rail) => push(Element::Rail(rail), None),
            Part::Arranged(arranged) => {
                push(Element::Arranged(arranged), None);
                self::parts(&arranged.parts, &address, false, all);
            }
            Part::Decided(_) => {}
        }
    }
}

fn nodes<'a>(nodes_in: &'a [Node], at: &Address, holder: &Address, all: &mut Vec<Walked<'a>>) {
    for (index, node) in nodes_in.iter().enumerate() {
        let address = at.then(Step::Node(index));
        let holder = if let Node::Group(_) = node { address.clone() } else { holder.clone() };
        all.push(Walked {
            element: Element::Node(node),
            address: address.clone(),
            holder: Some(holder.clone()),
            top: false,
        });
        nodes(node.children(), &address, &holder, all);
    }
}

/// The element with `id`.
pub(crate) fn find<'a>(board: &'a Board, id: &Id) -> Option<Walked<'a>> {
    elements(board).into_iter().find(|walked| walked.element.id() == Some(id))
}
