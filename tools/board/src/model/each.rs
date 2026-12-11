//! What `each` draws for one value of each list it's given: a dimension's, such as a handheld's reach, a combination,
//! or a state.

use std::fmt;
use std::rc::Rc;

use gpui_kit::{AnyElement, App, IntoElement as _, Window};
use look::DrawnFor;

use super::Board;
use super::board::{Choice, Question};
use super::node::{BoxKind, Node};
use super::walk::{Address, Element, elements};

/// A copy of what `each` draws, made for one value of each of its lists.
#[derive(Clone, Debug)]
pub(crate) struct For {
    /// The values' names, the column's first, then the row's and the grid's, such as `handheld`, which label the
    /// copy's column, row and grid, and are before each ID in it.
    pub names: Vec<String>,
    /// What it's drawn for, the outermost first: a reach, an input or both for each value that's a dimension's or a
    /// combination, and nothing for a state.
    pub scopes: Vec<Scope>,
    pub content: Vec<Node>,
}

impl For {
    /// As the outline names it, such as `handheld.touch`.
    pub(crate) fn called(&self) -> String {
        self.names.join(".")
    }
}

/// Draws what's built inside it for a value, as [`DrawnFor::around`] does. What's built reads the value as it's built,
/// so it's built inside.
#[derive(Clone)]
pub(crate) struct Scope(Rc<Around>);

type Around = dyn Fn(Build) -> AnyElement;

/// What's built inside a scope, as it's drawn there.
pub(crate) type Build = Box<dyn FnOnce(&mut Window, &mut App) -> AnyElement>;

impl Scope {
    pub(crate) fn of(value: impl DrawnFor) -> Self {
        Scope(Rc::new(move |build| value.around(build).into_any_element()))
    }

    pub(crate) fn around(&self, build: Build) -> AnyElement {
        (self.0)(build)
    }

    /// `build` inside each of `scopes`, the first outermost.
    pub(crate) fn all_around(scopes: Vec<Scope>, build: Build) -> Build {
        scopes.into_iter().rev().fold(build, |inner, scope| Box::new(move |_, _| scope.around(inner)))
    }
}

impl fmt::Debug for Scope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Scope").finish_non_exhaustive()
    }
}

/// The scopes of each copy that holds what's at `address`, the outermost first.
pub(crate) fn scopes_around(board: &Board, address: &Address) -> Vec<Scope> {
    elements(board)
        .into_iter()
        .filter_map(|walked| {
            let Element::Node(Node::For(each)) = walked.element else { return None };
            walked.address.holds(address).then(|| each.scopes.clone())
        })
        .flatten()
        .collect()
}

/// How a question's options are set out, by what each shows.
#[derive(Debug)]
pub(crate) enum Options<'a> {
    /// As a grid's columns, since each shows one `each` of one list, the same one, whose values' names are the rows.
    Columns(Vec<String>),
    /// Each under its name, as the question arranges them, since they show something else.
    AsSaid,
    /// Refused, since each shows one `each` of one list and this option's isn't the first's.
    OtherValues { option: &'a Choice, values: Vec<String>, first: Vec<String> },
}

/// How `question`'s options are set out. Each option seen beside the others for each value is the point of a grid, so
/// options that each show `each` for different values are a mistake rather than another way to set them out.
pub(crate) fn options_of(question: &Question) -> Options<'_> {
    let Some(lists) =
        question.options.iter().map(|choice| drawn_for(choice).map(|list| (choice, list))).collect::<Option<Vec<_>>>()
    else {
        return Options::AsSaid;
    };
    let mut lists = lists.into_iter();
    let Some((_, first)) = lists.next() else { return Options::AsSaid };
    match lists.find(|(_, list)| *list != first) {
        Some((option, values)) => Options::OtherValues { option, values, first },
        None => Options::Columns(first),
    }
}

/// The names of the values a question's options are drawn for, when they're a grid's columns.
pub(crate) fn options_as_columns(question: &Question) -> Option<Vec<String>> {
    match options_of(question) {
        Options::Columns(rows) => Some(rows),
        Options::AsSaid | Options::OtherValues { .. } => None,
    }
}

/// The names of the values an option shows one `each` of one list for.
fn drawn_for(choice: &Choice) -> Option<Vec<String>> {
    let [Node::Box(drawn)] = choice.content.as_slice() else { return None };
    if !matches!(drawn.kind, BoxKind::Each { rows: 1, .. }) {
        return None;
    }
    drawn
        .children
        .iter()
        .map(|copy| {
            let Node::For(each) = copy else { return None };
            let [name] = each.names.as_slice() else { return None };
            Some(name.clone())
        })
        .collect()
}
