//! A board as a tree of its parts, which [`crate::outline`] builds from a board's Rust and [`crate::view`] draws, and
//! the check every board passes.

mod approved;
mod board;
mod check;
mod component;
mod each;
mod layout;
mod node;
mod status;
mod walk;

pub use board::Arrange;
pub(crate) use board::{Arranged, Board, Choice, Decided, Note, Part, Question, Rail, Recommend, Said, Section};
pub(crate) use check::{About, check};
pub(crate) use component::{Component, Draw};
pub use each::DrawnAt;
pub(crate) use each::{Build, For, Scope, drawn_at, options_as_columns, scopes_around};
pub use layout::{Align, Flex, IntoLength, Justify, Length, Sides};
pub(crate) use layout::{At, Edge, Sizing};
pub use node::Canvas;
pub(crate) use node::{
    BoxKind, Boxed, Cut, Drawn, Group, Icon, Layout, Mark, Node, Screen, Shape, ShapeKind, Surface, Text, TextStyle,
    purpose,
};
pub use status::Status;
pub(crate) use walk::{Address, Element, Step, Walked, elements, find};
