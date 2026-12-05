//! How a draft lays out what's in it, and how big it is, each named as CSS names it.

use gpui_kit::{Pixels, px};
use look::{CardWidth, Color, DialogWidth};

/// Where what's in a box goes across its direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Start,
    Center,
    End,
    Stretch,
}

/// Where what's in a box goes along its direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Justify {
    Start,
    Center,
    End,
    /// The room left is between them.
    Between,
}

/// How a box or text takes up the room left in a row or column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flex {
    /// Neither grows nor shrinks.
    None,
    /// Takes the room left.
    Grow,
}

/// Which sides of a box its edge is on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sides {
    #[default]
    All,
    Top,
    Bottom,
    Left,
    Right,
}

/// How wide or tall a box or text is: a token, or, as [`IntoLength`] says, a whole number of points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Length {
    Points(Points),
    /// As wide or tall as what it's in.
    Fill,
    Card(CardWidth),
    Dialog(DialogWidth),
    /// The sidebar's, as wide as the app first opens it.
    Sidebar,
}

/// As the app's sidebar opens, which `look` has no token for, since only the app lays out its sides.
const SIDEBAR: Pixels = px(290.);

impl Length {
    /// How long it is, or `None` for one that's as long as what it's in or what it holds.
    pub fn points(self) -> Option<Pixels> {
        match self {
            Length::Points(points) => Some(px(f32::from(points.0))),
            Length::Fill => None,
            Length::Card(width) => width.width(),
            Length::Dialog(width) => Some(width.width()),
            Length::Sidebar => Some(SIDEBAR),
        }
    }
}

/// A whole number of points, more than none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Points(u16);

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("a length is a whole number of points more than 0")]
pub struct BadLength;

/// What a width or a height is given as. Besides the tokens, it's a whole number of points, for a size the app already
/// has that no token holds, such as a row's height. This is the one place that allows a number: without the `u16`
/// impl, a board can give none.
pub trait IntoLength {
    fn length(self) -> Result<Length, BadLength>;
}

impl IntoLength for Length {
    fn length(self) -> Result<Length, BadLength> {
        Ok(self)
    }
}

impl IntoLength for u16 {
    fn length(self) -> Result<Length, BadLength> {
        if self == 0 { Err(BadLength) } else { Ok(Length::Points(Points(self))) }
    }
}

/// Where a part goes, out of the flow of what it's in: whole points from that's top left corner, as a size is given.
/// A part written straight in the board is placed on the board's ground.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct At {
    pub x: u16,
    pub y: u16,
}

/// How big a part is, and where it goes when it's placed rather than set in the flow.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Sizing {
    /// `None` is as wide as what it holds.
    pub width: Option<Length>,
    pub height: Option<Length>,
    pub flex: Option<Flex>,
    pub at: Option<At>,
}

/// A box's edge, as wide as `look::EDGE`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Edge {
    pub color: Color,
    pub sides: Sides,
}
