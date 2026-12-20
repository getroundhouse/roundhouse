//! What lays out and explains a board: boxes, text, icons, shapes and marks, every value a token. They're never drawn
//! to look like a piece of the app, which a board shows as the app's code draws it.

use gpui_kit::assets::IconName;
use look::{Color, IconSize, Signal, Size, Space, Work};

use super::part::{Part, What};
use crate::model::{BoxKind, Boxed, Icon, Layout, Mark, Shape as Drawn, ShapeKind, Sizing, Surface, Text, TextStyle};
use crate::refusal::Problem;

/// Lays what it holds out one under another, each as wide as it.
#[track_caller]
pub fn stack() -> Part {
    boxed(BoxKind::Stack)
}

/// Lays what it holds out side by side, each centred from top to bottom.
#[track_caller]
pub fn across() -> Part {
    boxed(BoxKind::Across)
}

/// A surface, such as a card's or a highlight's, laid out as a stack.
#[track_caller]
pub fn panel() -> Part {
    boxed(BoxKind::Panel)
}

/// Lays what it holds out in rows of `columns`, each column as wide as what's widest in it.
#[track_caller]
pub fn grid(columns: u16) -> Part {
    let mut drawn = boxed(BoxKind::Grid(columns.max(1)));
    if columns == 0 {
        drawn.refuse(Problem::NoColumns);
    }
    drawn
}

#[track_caller]
pub(super) fn boxed(kind: BoxKind) -> Part {
    let boxed = Boxed {
        id: None,
        kind,
        layout: Layout::default(),
        surface: Surface::default(),
        sizing: Sizing::default(),
        text: TextStyle::default(),
        children: Vec::new(),
    };
    Part::new(What::Box { boxed, children: Vec::new() })
}

/// Words set as `.typeset(…)` and `.ink(…)` say, or as what it's in sets them.
#[track_caller]
pub fn text(words: impl Into<String>) -> Part {
    Part::new(What::Text(Text {
        id: None,
        style: TextStyle::default(),
        sizing: Sizing::default(),
        words: words.into(),
    }))
}

/// Words set as what they're in sets them, such as between two chips in a line.
#[track_caller]
pub fn words(words: impl Into<String>) -> Part {
    Part::new(What::Words(words.into()))
}

/// Any of Lucide's icons, though the app embeds only those it uses.
#[track_caller]
pub fn icon(name: IconName) -> Part {
    Part::new(What::Icon(Icon { id: None, name, size: IconSize::Regular, ink: None }))
}

/// A shape the board draws itself, such as a rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// A line as wide as what it's in, as thick as an edge.
    Rule,
    /// As big as an icon, `Regular` unless `.size(…)` says.
    Circle,
    Square,
}

#[track_caller]
pub fn shape(kind: Shape, ink: Color) -> Part {
    let kind = match kind {
        Shape::Rule => ShapeKind::Rule,
        Shape::Circle => ShapeKind::Circle(IconSize::Regular),
        Shape::Square => ShapeKind::Square(IconSize::Regular),
    };
    Part::new(What::Shape(Drawn { id: None, kind, ink }))
}

/// A workspace's or a chat's mark, held still, `Work::NoPr` and `Size::Row` unless `.work(…)` and `.size(…)` say.
#[track_caller]
pub fn mark(signal: Signal) -> Part {
    Part::new(What::Mark(Mark { id: None, signal, work: Work::NoPr, size: look::Size::Row }))
}

/// The same activity in a sidebar row and inline.
pub fn mark_sizes(work: Work, signal: Signal) -> Part {
    across()
        .gap(Space::Medium)
        .of([mark(signal).work(work).size(Size::Row), mark(signal).work(work).size(Size::Inline)])
}

/// How big an icon, a shape or a mark is: an icon's and a shape's an `IconSize`, and a mark's a `look::Size`.
pub trait PartSize: Copy {
    /// Sets it on `part`, or `false` if it isn't one this size is for.
    fn set(self, part: &mut Part) -> bool;
    fn goes_on() -> &'static [&'static str];
}

impl PartSize for IconSize {
    #[expect(clippy::wildcard_enum_match_arm, reason = "only an icon, a circle and a square have an icon's size")]
    fn set(self, part: &mut Part) -> bool {
        match &mut part.what {
            What::Icon(icon) => icon.size = self,
            What::Shape(Drawn { kind: ShapeKind::Circle(size) | ShapeKind::Square(size), .. }) => *size = self,
            _ => return false,
        }
        true
    }

    fn goes_on() -> &'static [&'static str] {
        &["icon", "shape(Shape::Circle, …)", "shape(Shape::Square, …)"]
    }
}

impl PartSize for look::Size {
    fn set(self, part: &mut Part) -> bool {
        let What::Mark(mark) = &mut part.what else { return false };
        mark.size = self;
        true
    }

    fn goes_on() -> &'static [&'static str] {
        &["mark"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_goes_on_only_what_takes_it() {
        let mut circle = shape(Shape::Circle, Color::done());
        let mut rule = shape(Shape::Rule, Color::edge());

        assert!(IconSize::Small.set(&mut circle));
        assert!(!IconSize::Small.set(&mut rule));
        assert!(!look::Size::Inline.set(&mut circle));
    }
}
