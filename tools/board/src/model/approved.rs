//! A board with only the screens every checkout has.

use super::board::{Board, Part};
use super::layout::Sizing;
use super::node::{BoxKind, Boxed, Layout, Node, Surface, TextStyle};
use crate::id::Id;

impl Board {
    /// The board with each screen the gallery draws only when it's asked, a window or a screen from a build, left as
    /// an empty box with the screen's ID, so a note pinned to it still finds it. A checkout may not have drawn those,
    /// or drew them from another time, so what's left is drawn the same in every checkout.
    pub(crate) fn with_approved_screens_only(mut self) -> Board {
        parts(&mut self.parts);
        self
    }
}

fn parts(parts_in: &mut [Part]) {
    for part in parts_in {
        match part {
            Part::Section(section) => nodes(&mut section.content),
            Part::Question(question) => {
                nodes(&mut question.content);
                for choice in &mut question.options {
                    nodes(&mut choice.content);
                }
            }
            Part::Arranged(arranged) => parts(&mut arranged.parts),
            Part::Note(_) | Part::Decided(_) | Part::Rail(_) => {}
        }
    }
}

fn nodes(nodes_in: &mut [Node]) {
    for node in nodes_in {
        match node {
            Node::Screen(screen) => {
                if !screen.drawn.approved() {
                    let id = screen.id.take();
                    *node = Node::Box(empty(id));
                }
            }
            Node::Box(boxed) => nodes(&mut boxed.children),
            Node::Group(group) => nodes(&mut group.content),
            Node::Component(component) => nodes(&mut component.children),
            Node::For(each) => nodes(&mut each.content),
            Node::Says(_)
            | Node::Text(_)
            | Node::Icon(_)
            | Node::Shape(_)
            | Node::Mark(_)
            | Node::Words(_)
            | Node::Note(_) => {}
        }
    }
}

fn empty(id: Option<Id>) -> Boxed {
    Boxed {
        id,
        kind: BoxKind::Stack,
        layout: Layout::default(),
        surface: Surface::default(),
        sizing: Sizing::default(),
        text: TextStyle::default(),
        children: Vec::new(),
    }
}
