use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;

use gpui_kit::{AnyElement, IntoElement as _, div};

use super::node::Node;
use crate::id::Id;

/// A real component, as the app draws it.
#[derive(Clone)]
pub(crate) struct Component {
    /// What a note is pinned to.
    pub id: Id,
    /// As `look` names its type, such as `Chip`, which the outline calls it by.
    pub name: &'static str,
    /// What it holds that the board draws, such as a list row's words.
    pub children: Vec<Node>,
    pub draw: Draw,
    /// Drawn at a handheld's sizes, whatever reach the rest of the board is drawn at.
    pub handheld: bool,
}

/// `look`'s builder for a component, which is used up as it's drawn, so a board is made again for each frame it's drawn
/// in.
#[derive(Clone)]
pub(crate) struct Draw(Rc<RefCell<Option<Builder>>>);

type Builder = Box<dyn FnOnce(Vec<AnyElement>) -> AnyElement>;

impl Draw {
    /// `draw` is given what the component holds, already drawn.
    pub(crate) fn new(draw: impl FnOnce(Vec<AnyElement>) -> AnyElement + 'static) -> Self {
        Draw(Rc::new(RefCell::new(Some(Box::new(draw)))))
    }

    /// The component, holding `children`. Drawn a second time, it's nothing.
    pub(crate) fn drawn(&self, children: Vec<AnyElement>) -> AnyElement {
        match self.0.borrow_mut().take() {
            Some(draw) => draw(children),
            None => div().into_any_element(),
        }
    }
}

impl fmt::Debug for Component {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Component")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("children", &self.children)
            .finish_non_exhaustive()
    }
}
