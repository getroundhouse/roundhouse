//! What `each` draws for one of the values it's given: a dimension's, such as a handheld's reach, or a combination.

use std::fmt;
use std::rc::Rc;

use gpui_kit::{AnyElement, App, IntoElement as _, Window};
use look::DrawnFor;

use super::Board;
use super::node::Node;
use super::walk::{Address, Element, elements};

/// A copy of what `each` holds, drawn for one value, under the value's name.
#[derive(Clone, Debug)]
pub(crate) struct For {
    /// The value's name, such as `handheld`, which labels the copy and is before each ID in it.
    pub name: String,
    pub scope: Scope,
    pub content: Vec<Node>,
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

/// The scope of each copy that holds what's at `address`, the outermost first.
pub(crate) fn scopes_around(board: &Board, address: &Address) -> Vec<Scope> {
    elements(board)
        .into_iter()
        .filter_map(|walked| {
            let Element::Node(Node::For(each)) = walked.element else { return None };
            walked.address.holds(address).then(|| each.scope.clone())
        })
        .collect()
}
