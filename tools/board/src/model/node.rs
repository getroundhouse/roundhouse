use gpui_kit::assets::IconName;
use look::{Color, Corner, IconSize, Signal, Space, Strength, Type, Work};

use super::board::{Note, Said};
use super::component::Component;
use super::each::For;
use super::layout::{Align, Edge, Justify, Sizing};
use crate::id::Id;
use crate::refusal::Place;

/// What's in a section, an option or a box: a real component, a screen, or what lays out and explains the board, which
/// is called a layout part here. A layout part's ID is `None` unless it's given one, since only what a note is pinned
/// to needs one.
#[derive(Clone, Debug)]
pub(crate) enum Node {
    /// A paragraph of what the board says, such as what a section shows.
    Says(Said),
    /// A part of a section, under its own heading.
    Group(Group),
    /// How it is now: the gallery's approved picture of one of the app's screens, at its true size.
    Screen(Screen),
    Box(Boxed),
    Text(Text),
    Icon(Icon),
    Shape(Shape),
    Mark(Mark),
    /// Words set in what they're in, as it sets them.
    Words(String),
    Component(Component),
    /// What `each` holds, drawn for one of its values.
    For(For),
    /// A note written where it's drawn, such as beside what it's pinned to.
    Note(Note),
}

impl Node {
    pub(crate) fn id(&self) -> Option<&Id> {
        match self {
            Node::Group(group) => group.id.as_ref(),
            Node::Screen(screen) => screen.id.as_ref(),
            Node::Box(boxed) => boxed.id.as_ref(),
            Node::Text(text) => text.id.as_ref(),
            Node::Icon(icon) => icon.id.as_ref(),
            Node::Shape(shape) => shape.id.as_ref(),
            Node::Mark(mark) => mark.id.as_ref(),
            Node::Component(component) => Some(&component.id),
            Node::Note(note) => note.id.as_ref(),
            Node::Says(_) | Node::Words(_) | Node::For(_) => None,
        }
    }

    /// What it holds.
    pub(crate) fn children(&self) -> &[Node] {
        match self {
            Node::Box(boxed) => &boxed.children,
            Node::Group(group) => &group.content,
            Node::Component(component) => &component.children,
            Node::For(each) => &each.content,
            Node::Screen(_)
            | Node::Says(_)
            | Node::Text(_)
            | Node::Icon(_)
            | Node::Shape(_)
            | Node::Mark(_)
            | Node::Words(_)
            | Node::Note(_) => &[],
        }
    }
}

/// The first `says`, before anything else, is what its section, part or question is for, and the rest is what it shows.
pub(crate) fn purpose(mut nodes: Vec<Node>) -> (Option<Said>, Vec<Node>) {
    match nodes.first() {
        Some(Node::Says(says)) => {
            let says = says.clone();
            nodes.remove(0);
            (Some(says), nodes)
        }
        _ => (None, nodes),
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Group {
    pub id: Option<Id>,
    pub title: String,
    /// What it's for.
    pub says: Option<Said>,
    pub content: Vec<Node>,
    pub sizing: Sizing,
}

#[derive(Clone, Debug)]
pub(crate) struct Screen {
    pub id: Option<Id>,
    /// As the gallery names it, such as `request-failed`, or `phone/chat` for the iPhone's.
    pub name: String,
    /// Which of the gallery's pictures of it is shown.
    pub drawn: Drawn,
    /// The part of it that's shown, or `None` for all of it.
    pub cut: Option<Cut>,
    /// Each place in what's shown that has a ring round it, as a box from the top left of what's shown.
    pub rings: Vec<Cut>,
    /// Where it was written, which a refusal of its name, its cut or a ring says.
    pub written: Place,
}

/// Which of the gallery's pictures of a screen a board shows. The approved one unless it says.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Drawn {
    /// The whole window the gallery drew the screen in, before it cropped it to the screen's frame.
    pub window: bool,
    /// The build it was drawn from, by the name it was drawn under, or `None` for the checkout as it is. A picture
    /// from a build is as the gallery crops it, unless `window` says the whole window.
    pub built: Option<Id>,
}

impl Drawn {
    /// Whether it's the approved picture, which every checkout has.
    pub(crate) fn approved(&self) -> bool {
        !self.window && self.built.is_none()
    }
}

/// A box in whole points of a screen, from its top left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Cut {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
}

/// A layout box, which holds others.
#[derive(Clone, Debug)]
pub(crate) struct Boxed {
    pub id: Option<Id>,
    pub kind: BoxKind,
    pub layout: Layout,
    pub surface: Surface,
    pub sizing: Sizing,
    /// What the words in it are set in, unless they say otherwise.
    pub text: TextStyle,
    pub children: Vec<Node>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BoxKind {
    /// Down, each as wide as it, as the kit's `v_flex` lays out.
    Stack,
    /// Across, centred down, as the kit's `h_flex` lays out.
    Across,
    /// A surface, such as a card's or a highlight's, laid out as a stack.
    Panel,
    /// In rows of this many columns, each as wide as the widest of them.
    Grid(u16),
    /// What `each` draws: `columns` copies to a row, `rows` rows to a grid, and a grid for each value of a third
    /// list, each copy at its top left.
    Each { columns: u16, rows: u16 },
    /// A rule: its headline, its explanation, then any pictures of it.
    Rule,
}

impl BoxKind {
    /// As it's written, such as `stack`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            BoxKind::Stack => "stack",
            BoxKind::Across => "across",
            BoxKind::Panel => "panel",
            BoxKind::Grid(_) => "grid",
            BoxKind::Each { .. } => "each",
            BoxKind::Rule => "explained",
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Layout {
    /// `None` is what its kind sets: centred down for `across`, stretched across for the others.
    pub align: Option<Align>,
    pub justify: Option<Justify>,
    pub gap: Option<Space>,
    /// At its left and right.
    pub pad_x: Option<Space>,
    /// At its top and bottom.
    pub pad_y: Option<Space>,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Surface {
    pub fill: Option<Color>,
    /// How strongly the fill is drawn over what's under it, `None` for all of it.
    pub strength: Option<Strength>,
    pub edge: Option<Edge>,
    pub corner: Option<Corner>,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct TextStyle {
    pub kind: Option<Type>,
    /// One of the board's kinds of text, which only what lays out and explains a board is set in.
    pub canvas: Option<Canvas>,
    pub ink: Option<Color>,
    pub emphasis: bool,
}

/// A kind of text the board sets its parts in, larger than the app's, since a board is read zoomed out. Words a board
/// writes take one with `.canvas(…)`, such as a label under a picture. What a board shows of the app is set in `look`'s
/// kinds, as the app sets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Canvas {
    /// The board's name.
    Title,
    /// A section's name.
    Section,
    /// A part's name, a question's, or the rail's headings.
    Part,
    /// What a principle or a rule says, over its explanation.
    Headline,
    /// What the board says, and a principle's or a rule's explanation.
    Prose,
    /// A value's name over its copy, and a screen's caption.
    Label,
}

/// Text the board sets itself.
#[derive(Clone, Debug)]
pub(crate) struct Text {
    pub id: Option<Id>,
    pub style: TextStyle,
    pub sizing: Sizing,
    pub words: String,
}

/// One of the app's icons, by itself.
#[derive(Clone, Debug)]
pub(crate) struct Icon {
    pub id: Option<Id>,
    pub name: IconName,
    pub size: IconSize,
    /// `None` is the colour of the text it's in.
    pub ink: Option<Color>,
}

/// A shape the board draws itself, in a colour.
#[derive(Clone, Debug)]
pub(crate) struct Shape {
    pub id: Option<Id>,
    pub kind: ShapeKind,
    pub ink: Color,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ShapeKind {
    /// As big as an icon of that size.
    Circle(IconSize),
    Square(IconSize),
    /// A line as wide as what it's in, as thick as an edge.
    Rule,
}

/// A chat's or a workspace's mark, held still.
#[derive(Clone, Debug)]
pub(crate) struct Mark {
    pub id: Option<Id>,
    pub signal: Signal,
    pub work: Work,
    pub size: look::Size,
}
