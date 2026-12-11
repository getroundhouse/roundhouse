//! A board's layout once it's measured: each element's box, and what the outline and a warning call the element.

use std::fmt::Write as _;

use gpui_kit::{Bounds, Pixels};

use crate::model::{Address, Board, Element, Node, Note, Screen, Step, Walked, elements};
use crate::view::{Line, Measured, Pins};

/// A board laid out and measured.
pub(super) struct Laid {
    /// The whole of what's drawn, in the window it was laid out in, whose top left is the board's.
    pub drawn: Bounds<Pixels>,
    pub measured: Measured,
    pub pins: Pins,
}

impl Laid {
    pub(super) fn lines(&self) -> &[Line] {
        self.pins.placed.as_ref().map_or(&[], |placed| placed.lines.as_slice())
    }

    pub(super) fn bounds(&self, address: &Address) -> Option<Bounds<Pixels>> {
        self.measured.boxes.get(address).copied()
    }
}

/// A screen with which of the gallery's pictures of it it is, where it isn't the approved one.
fn screen_kind(screen: &Screen) -> String {
    let window = if screen.drawn.window { " in its window" } else { "" };
    let built = screen.drawn.built.as_ref().map_or_else(String::new, |built| format!(" built as {built}"));
    format!("screen{window}{built}")
}

/// An element as the outline names it: what it is, its ID and a few of its words.
fn label(walked: &Walked<'_>) -> String {
    let (kind, words): (String, Option<&str>) = match walked.element {
        Element::Section(section) => ("section".into(), Some(&section.title)),
        Element::Question(question) => ("question".into(), Some(&question.title)),
        Element::Choice(choice) => ("option".into(), Some(&choice.title)),
        Element::Note(note) => of_note(note),
        Element::Rail(_) => ("rail".into(), None),
        Element::Arranged(arranged) => (arranged.kind().name().into(), None),
        Element::Node(node) => match node {
            Node::Says(says) => ("says".into(), Some(&says.words)),
            Node::Group(group) => ("part".into(), Some(&group.title)),
            Node::Screen(screen) => (screen_kind(screen), Some(&screen.name)),
            Node::Box(boxed) => (boxed.kind.name().into(), None),
            Node::Text(text) => ("text".into(), Some(&text.words)),
            Node::Icon(icon) => (format!("icon {:?}", icon.name), None),
            Node::Shape(_) => ("shape".into(), None),
            Node::Mark(mark) => (format!("mark {:?}", mark.signal), None),
            Node::Words(words) => ("words".into(), Some(words)),
            Node::Component(component) => (component.name.into(), None),
            Node::For(each) => (format!("for {}", each.called()), None),
            Node::Note(written) => of_note(written),
        },
    };
    let mut said = kind;
    if let Some(id) = walked.element.id() {
        let _ = write!(said, " #{id}");
    }
    if let Some(words) = words.filter(|words| !words.is_empty()) {
        let short: String = words.chars().take(WORDS).collect();
        let more = if words.chars().count() > WORDS { "…" } else { "" };
        let _ = write!(said, " \"{short}{more}\"");
    }
    said
}

/// How many of an element's letters the outline names it by.
const WORDS: usize = 40;

fn of_note(note: &Note) -> (String, Option<&str>) {
    (format!("note on {}", note.on), Some(&note.words.words))
}

/// What isn't an element of the board but is drawn for it: its head, which is its status, its title and what it's for,
/// and the rail where the board doesn't put it.
const DRAWN_FOR_IT: [(Step, &str); 2] = [(Step::Head, "head"), (Step::Rail, "rail")];

/// Each element and what's drawn for the board, with its box.
pub(super) fn measured_elements(board: &Board, laid: &Laid) -> Vec<(Address, String, Option<Bounds<Pixels>>)> {
    let mut all = Vec::new();
    for (step, label) in DRAWN_FOR_IT {
        let address = Address(vec![step]);
        if let Some(bounds) = laid.bounds(&address) {
            all.push((address, label.to_string(), Some(bounds)));
        }
    }
    for walked in elements(board) {
        all.push((walked.address.clone(), label(&walked), laid.bounds(&walked.address)));
    }
    all
}

/// A length in points, to a tenth.
pub(super) fn points(value: Pixels) -> String {
    let value = (f32::from(value) * 10.0).round() / 10.0;
    if value.fract() == 0.0 { format!("{value:.0}") } else { format!("{value:.1}") }
}
