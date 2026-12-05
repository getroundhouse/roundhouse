//! What a board's layout says once it's measured: each element's box, and what looks wrong in it, such as a note's
//! line across another part, for `inspect` to print and `render` to warn of.

use std::collections::HashMap;
use std::fmt::Write as _;

use gpui_kit::{Bounds, Pixels, Point, px};

use crate::id::Id;
use crate::model::{Address, Board, Element, Node, Note, Step, Walked, elements, find};
use crate::view::{Line, Measured, Pins};

/// A board laid out and measured.
pub(super) struct Laid {
    /// The whole of what's drawn, in the window it was laid out in, whose top left is the board's.
    pub drawn: Bounds<Pixels>,
    pub measured: Measured,
    pub pins: Pins,
}

/// Less than this apart, two edges are taken as touching.
const TOUCHING: f32 = 0.5;

impl Laid {
    fn lines(&self) -> &[Line] {
        self.pins.placed.as_ref().map_or(&[], |placed| placed.lines.as_slice())
    }

    fn bounds(&self, address: &Address) -> Option<Bounds<Pixels>> {
        self.measured.boxes.get(address).copied()
    }
}

/// An element as `inspect` names it: what it is, its ID and a few of its words.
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
            Node::Screen(screen) => ("screen".into(), Some(&screen.name)),
            Node::Box(boxed) => (boxed.kind.name().into(), None),
            Node::Text(text) => ("text".into(), Some(&text.words)),
            Node::Icon(icon) => (format!("icon {:?}", icon.name), None),
            Node::Shape(_) => ("shape".into(), None),
            Node::Mark(mark) => (format!("mark {:?}", mark.signal), None),
            Node::Words(words) => ("words".into(), Some(words)),
            Node::Component(component) => (component.name.into(), None),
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

/// How many of an element's letters `inspect` names it by.
const WORDS: usize = 40;

fn of_note(note: &Note) -> (String, Option<&str>) {
    (format!("note on {}", note.on), Some(&note.words.words))
}

/// What isn't an element of the board but is drawn for it: its head, and the rail where the board doesn't put it.
const DRAWN_FOR_IT: [(Step, &str); 2] =
    [(Step::Head, "the status, title and what the board's for"), (Step::Rail, "rail")];

/// Each element and what's drawn for the board, with its box.
fn measured_elements(board: &Board, laid: &Laid) -> Vec<(Address, String, Option<Bounds<Pixels>>)> {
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

/// An element's address, what it's called, and its box.
type Boxed<'a> = (&'a Address, &'a str, Bounds<Pixels>);

/// Every warning, one sentence each.
pub(super) fn warnings(board: &Board, laid: &Laid, only: Option<&Id>) -> Vec<String> {
    let all = measured_elements(board, laid);
    let only = only.and_then(|id| find(board, id)).map(|walked| walked.address);
    let within = |address: &Address| only.as_ref().is_none_or(|only| only.holds(address));
    let named: HashMap<&Address, &str> = all.iter().map(|(address, label, _)| (address, label.as_str())).collect();
    let boxed: Vec<Boxed<'_>> =
        all.iter().filter_map(|(address, label, bounds)| Some((address, label.as_str(), (*bounds)?))).collect();
    let mut said = past_what_holds_them(&boxed, &named, laid, &within);
    said.extend(overlapping_parts(&boxed, laid, &within));
    said.extend(lines_across(&boxed, &named, laid, &within));
    said
}

/// Each element past what holds it, or past the board, and words that don't fit their box.
fn past_what_holds_them(
    boxed: &[Boxed<'_>],
    named: &HashMap<&Address, &str>,
    laid: &Laid,
    within: &dyn Fn(&Address) -> bool,
) -> Vec<String> {
    let mut said = Vec::new();
    for &(address, label, bounds) in boxed {
        if !within(address) {
            continue;
        }
        let holder = std::iter::successors(address.parent(), Address::parent)
            .find_map(|parent| Some((named.get(&parent).copied()?, laid.bounds(&parent)?)));
        if let Some((holder, outer)) = holder
            && let Some(side) = past(bounds, outer)
        {
            said.push(format!("{label} runs {side} of {holder}, which holds it"));
        } else if let Some(side) = past(bounds, laid.drawn) {
            said.push(format!("{label} runs {side} of the board"));
        }
        if let Some(words) = laid.bounds(&address.then(Step::Words))
            && let Some(side) = past(words, bounds)
        {
            said.push(format!("{label}: its words don't fit its box, and run {side}, so they're cut off or overflow"));
        }
    }
    said
}

/// Each element over another beside it. A note in a column is drawn inside the part beside it, apart from the others.
fn overlapping_parts(boxed: &[Boxed<'_>], laid: &Laid, within: &dyn Fn(&Address) -> bool) -> Vec<String> {
    let apart: Vec<&Boxed<'_>> = boxed.iter().filter(|(address, _, _)| !laid.pins.in_a_column(address)).collect();
    let mut said = Vec::new();
    for (index, &&(address, label, bounds)) in apart.iter().enumerate() {
        for &&(other, other_label, other_bounds) in &apart[index + 1..] {
            if address.parent() == other.parent() && within(address) && overlapping(bounds, other_bounds) {
                said.push(format!("{label} and {other_label} overlap"));
            }
        }
    }
    said
}

/// Each note's line across another part, or across another note's line.
fn lines_across(
    boxed: &[Boxed<'_>],
    named: &HashMap<&Address, &str>,
    laid: &Laid,
    within: &dyn Fn(&Address) -> bool,
) -> Vec<String> {
    let mut said = Vec::new();
    let lines = laid.lines();
    for line in lines.iter().filter(|line| within(&line.note)) {
        let note = named.get(&line.note).copied().unwrap_or("a note");
        for &(address, label, bounds) in boxed {
            let at_an_end = address.holds(&line.note)
                || address.holds(&line.on)
                || line.on.holds(address)
                || line.note.holds(address);
            if !at_an_end && line.segments.iter().any(|&(from, to)| crosses(from, to, bounds)) {
                said.push(format!("{note}: its line crosses {label}. Write the note beside what it's pinned to"));
            }
        }
    }
    for (index, line) in lines.iter().enumerate() {
        for other in &lines[index + 1..] {
            let crossing = line.segments.iter().any(|&one| other.segments.iter().any(|&two| cut(one, two)));
            if crossing && within(&line.note) {
                let (one, two) = (named.get(&line.note).copied(), named.get(&other.note).copied());
                said.push(format!("the lines of {} and {} cross", one.unwrap_or("a note"), two.unwrap_or("a note")));
            }
        }
    }
    said
}

/// Which side `inner` runs past `outer` on, and by how much, if it does.
fn past(inner: Bounds<Pixels>, outer: Bounds<Pixels>) -> Option<String> {
    let sides = [
        ("past the left", outer.left() - inner.left()),
        ("past the top", outer.top() - inner.top()),
        ("past the right", inner.right() - outer.right()),
        ("past the bottom", inner.bottom() - outer.bottom()),
    ];
    let (side, by) = sides.into_iter().max_by(|a, b| f32::from(a.1).total_cmp(&f32::from(b.1)))?;
    (f32::from(by) > TOUCHING).then(|| format!("{}pt {side}", points(by)))
}

fn overlapping(a: Bounds<Pixels>, b: Bounds<Pixels>) -> bool {
    let across = a.right().min(b.right()) - a.left().max(b.left());
    let down = a.bottom().min(b.bottom()) - a.top().max(b.top());
    f32::from(across) > TOUCHING && f32::from(down) > TOUCHING
}

/// Whether the line from `from` to `to`, across or down, passes through the inside of `bounds`.
fn crosses(from: Point<Pixels>, to: Point<Pixels>, bounds: Bounds<Pixels>) -> bool {
    let inside = |value: Pixels, low: Pixels, high: Pixels| value > low + px(TOUCHING) && value < high - px(TOUCHING);
    let reach = |a: Pixels, b: Pixels, low: Pixels, high: Pixels| f32::from(a.max(b).min(high) - a.min(b).max(low));
    if (from.y - to.y).abs() < px(TOUCHING) {
        inside(from.y, bounds.top(), bounds.bottom()) && reach(from.x, to.x, bounds.left(), bounds.right()) > TOUCHING
    } else {
        inside(from.x, bounds.left(), bounds.right()) && reach(from.y, to.y, bounds.top(), bounds.bottom()) > TOUCHING
    }
}

/// Whether two lines, each across or down, cut through each other, rather than meeting at an end.
fn cut(one: (Point<Pixels>, Point<Pixels>), two: (Point<Pixels>, Point<Pixels>)) -> bool {
    let level = |(from, to): (Point<Pixels>, Point<Pixels>)| (from.y - to.y).abs() < px(TOUCHING);
    let (across, down) = match (level(one), level(two)) {
        (true, false) => (one, two),
        (false, true) => (two, one),
        _ => return false,
    };
    let (left, right) = (across.0.x.min(across.1.x), across.0.x.max(across.1.x));
    let (top, bottom) = (down.0.y.min(down.1.y), down.0.y.max(down.1.y));
    let (x, y) = (down.0.x, across.0.y);
    x > left + px(TOUCHING) && x < right - px(TOUCHING) && y > top + px(TOUCHING) && y < bottom - px(TOUCHING)
}

pub(super) fn points(value: Pixels) -> String {
    let value = (f32::from(value) * 10.).round() / 10.;
    if value.fract() == 0. { format!("{value:.0}") } else { format!("{value:.1}") }
}

/// Each element under `only`, or the whole board, a line each, indented as it's held, with its box in points from
/// the board's top left, then every warning.
pub(super) fn inspected(board: &Board, laid: &Laid, only: Option<&Id>) -> String {
    let mut said = String::new();
    let top = only.and_then(|id| find(board, id)).map(|walked| walked.address);
    let drawn = laid.drawn;
    let _ = writeln!(
        said,
        "board \"{}\" is {} by {} points",
        board.title,
        points(drawn.size.width),
        points(drawn.size.height)
    );
    let _ = writeln!(said, "each element: what it is, its ID, its words, then x, y, width and height in points");
    for (address, label, bounds) in measured_elements(board, laid) {
        if top.as_ref().is_some_and(|top| !top.holds(&address)) {
            continue;
        }
        let depth = address.0.len() - top.as_ref().map_or(1, |top| top.0.len());
        let indent = "  ".repeat(depth + 1);
        let at = match bounds {
            Some(bounds) => format!(
                "{}, {}, {} × {}",
                points(bounds.left() - drawn.left()),
                points(bounds.top() - drawn.top()),
                points(bounds.size.width),
                points(bounds.size.height)
            ),
            None => "not measured, since it's inside a component".to_string(),
        };
        let _ = writeln!(said, "{indent}{label}  {at}");
    }
    let warnings = warnings(board, laid, only);
    if warnings.is_empty() {
        said.push_str("no warnings\n");
    } else {
        let _ = writeln!(said, "warnings: {}", warnings.len());
        for warning in warnings {
            let _ = writeln!(said, "  {warning}");
        }
    }
    said
}
