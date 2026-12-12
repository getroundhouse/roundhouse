//! What's said of a part after it's made, such as `.gap(Space::Small)`. One given to a part that doesn't take it is
//! refused where it was written.

use look::{Color, Corner, Space, Strength, Type, Work};

use super::layout::PartSize;
use super::part::{Part, What, id_of};
use crate::model::{
    Align, Arrange, At, BoxKind, Boxed, Canvas, Cut, Edge, Flex, IntoLength, Justify, Sides, Sizing, TextStyle,
};
use crate::refusal::Problem;

const BOXES: &[&str] = &["stack", "across", "grid", "panel", "each"];
const FLEXED: &[&str] = &["stack", "across", "grid", "panel", "each", "text"];
const SIZED: &[&str] =
    &["stack", "across", "grid", "panel", "each", "text", "section", "part", "question", "option", "rail"];
const WIDE: &[&str] = &[
    "stack",
    "across",
    "grid",
    "panel",
    "each",
    "text",
    "section",
    "part",
    "question",
    "option",
    "rail",
    "says",
    "cost",
    "recommend",
    "note",
];
const PLACED: &[&str] = &["stack", "across", "grid", "panel", "each", "text", "section", "question", "note", "rail"];
const INKED: &[&str] = &["stack", "across", "grid", "panel", "each", "text", "icon", "shape"];
const HOLDERS: &[&str] = &["section", "part", "question", "option", "stack", "across", "grid", "panel", "holder"];
const NAMED: &[&str] =
    &["section", "part", "screen", "stack", "across", "grid", "panel", "each", "text", "icon", "shape", "mark", "note"];

impl Part {
    /// What it holds, in order.
    #[track_caller]
    #[must_use]
    pub fn of<const N: usize>(mut self, parts: [Part; N]) -> Self {
        // What `each` holds is what its helper makes.
        if matches!(&self.what, What::Box { boxed, .. } if matches!(boxed.kind, BoxKind::Each { .. })) {
            return self.not_for("of", HOLDERS);
        }
        let Some(held) = self.what.held() else { return self.not_for("of", HOLDERS) };
        held.extend(parts);
        self
    }

    /// Its ID, which a note is pinned to. A question's, an option's and a component's is its first argument.
    #[track_caller]
    #[must_use]
    pub fn id(mut self, id: &str) -> Self {
        let id = id_of(id, ".id", &mut self.refused);
        let Some(slot) = self.what.id_slot() else { return self.not_for("id", NAMED) };
        *slot = id;
        self
    }

    #[track_caller]
    #[must_use]
    pub fn gap(self, gap: Space) -> Self {
        self.boxed("gap", |boxed| boxed.layout.gap = Some(gap))
    }

    /// Inside it on every side.
    #[track_caller]
    #[must_use]
    pub fn pad(self, pad: Space) -> Self {
        self.boxed("pad", |boxed| (boxed.layout.pad_x, boxed.layout.pad_y) = (Some(pad), Some(pad)))
    }

    /// Inside it at its left and right.
    #[track_caller]
    #[must_use]
    pub fn pad_x(self, pad: Space) -> Self {
        self.boxed("pad_x", |boxed| boxed.layout.pad_x = Some(pad))
    }

    /// Inside it at its top and bottom.
    #[track_caller]
    #[must_use]
    pub fn pad_y(self, pad: Space) -> Self {
        self.boxed("pad_y", |boxed| boxed.layout.pad_y = Some(pad))
    }

    #[track_caller]
    #[must_use]
    pub fn align(self, align: Align) -> Self {
        self.boxed("align", |boxed| boxed.layout.align = Some(align))
    }

    #[track_caller]
    #[must_use]
    pub fn justify(self, justify: Justify) -> Self {
        self.boxed("justify", |boxed| boxed.layout.justify = Some(justify))
    }

    #[track_caller]
    #[must_use]
    pub fn fill(self, fill: Color) -> Self {
        self.boxed("fill", |boxed| boxed.surface.fill = Some(fill))
    }

    /// How much of its fill shows.
    #[track_caller]
    #[must_use]
    pub fn strength(self, strength: Strength) -> Self {
        self.boxed("strength", |boxed| boxed.surface.strength = Some(strength))
    }

    /// An edge 1pt wide, on every side unless `.sides(…)` says.
    #[track_caller]
    #[must_use]
    pub fn edge(self, color: Color) -> Self {
        self.boxed("edge", |boxed| {
            let sides = boxed.surface.edge.map_or(Sides::All, |edge| edge.sides);
            boxed.surface.edge = Some(Edge { color, sides });
        })
    }

    /// Which sides its edge is on, after `.edge(…)`.
    #[track_caller]
    #[must_use]
    pub fn sides(mut self, sides: Sides) -> Self {
        if let What::Box { boxed: Boxed { surface, .. }, .. } = &mut self.what
            && surface.edge.is_none()
        {
            return self.not_for("sides", &["stack, across or panel after `.edge(…)`"]);
        }
        self.boxed("sides", |boxed| boxed.surface.edge = boxed.surface.edge.map(|edge| Edge { sides, ..edge }))
    }

    #[track_caller]
    #[must_use]
    pub fn corner(self, corner: Corner) -> Self {
        self.boxed("corner", |boxed| boxed.surface.corner = Some(corner))
    }

    /// A length: `Length::Fill`, `Length::Card(…)`, `Length::Dialog(…)` or a whole number of points.
    /// A sentence, a cost, a recommendation and a note wrap at it.
    #[track_caller]
    #[must_use]
    pub fn width(mut self, width: impl IntoLength) -> Self {
        let Ok(width) = width.length() else { return self.refused_with(Problem::NoLength { method: "width" }) };
        if let Some(said) = self.what.said() {
            said.width = Some(width);
            return self;
        }
        self.sized("width", |sizing| sizing.width = Some(width))
    }

    /// Out of the flow, at `x` and `y` whole points from the top left of what it's in, or of the board's ground for a
    /// part written straight in the board.
    #[track_caller]
    #[must_use]
    pub fn at(mut self, x: u16, y: u16) -> Self {
        let at = At { x, y };
        if let What::Note { at: placed, .. } = &mut self.what {
            *placed = Some(at);
            return self;
        }
        let placed = !matches!(self.what, What::Choice { .. } | What::Group { .. });
        let Some(sizing) = self.what.sizing().filter(|_| placed) else { return self.not_for("at", PLACED) };
        sizing.at = Some(at);
        self
    }

    /// The part of a screen that's shown: a box `width` by `height`, in whole points of the screen, `x` and `y` from
    /// its top left. A box that runs past the screen is refused as the board is drawn, when the image's size is read.
    #[track_caller]
    #[must_use]
    pub fn cut(mut self, x: u16, y: u16, width: u16, height: u16) -> Self {
        let What::Screen { cut, .. } = &mut self.what else { return self.not_for("cut", &["screen"]) };
        *cut = Some(Cut { x, y, width, height });
        if width == 0 || height == 0 {
            self.refuse(Problem::EmptyCut);
        }
        self
    }

    /// The whole window the gallery drew the screen in, before it cropped it, with an edge round it: the screen in its
    /// place, for a part that's only judged with what's round it. The gallery draws it into `.context/gallery` when
    /// it's asked to, as `docs/reference/boards.md` says, so it's the checkout as it was then.
    #[track_caller]
    #[must_use]
    pub fn window(mut self) -> Self {
        let What::Screen { drawn, .. } = &mut self.what else { return self.not_for("window", &["screen"]) };
        drawn.window = true;
        self
    }

    /// The screen as a build with a change draws it, which is how an option that's built in the app is shown. `name`
    /// is what the gallery was told to draw it under, such as `red`.
    #[track_caller]
    #[must_use]
    pub fn built(mut self, name: &str) -> Self {
        let name = id_of(name, ".built", &mut self.refused);
        let What::Screen { drawn, .. } = &mut self.what else { return self.not_for("built", &["screen"]) };
        drawn.built = name;
        self
    }

    /// A ring round a box of what the screen shows, `width` by `height` in whole points, `x` and `y` from the top
    /// left of what's shown, to say where to look in it. A screen takes several.
    #[track_caller]
    #[must_use]
    pub fn ring(mut self, x: u16, y: u16, width: u16, height: u16) -> Self {
        let What::Screen { rings, .. } = &mut self.what else { return self.not_for("ring", &["screen"]) };
        rings.push(Cut { x, y, width, height });
        if width == 0 || height == 0 {
            self.refuse(Problem::EmptyRing);
        }
        self
    }

    /// How a question's options are set out: `Arrange::Stack`, one under another, which it is unless it says,
    /// `Arrange::Across`, or `Arrange::Grid(columns)`.
    #[track_caller]
    #[must_use]
    pub fn options(mut self, arrange: Arrange) -> Self {
        let What::Question { arrange: set, .. } = &mut self.what else { return self.not_for("options", &["question"]) };
        *set = arrange;
        if arrange == Arrange::Grid(0) {
            self.refuse(Problem::NoColumns);
        }
        self
    }

    #[track_caller]
    #[must_use]
    pub fn height(self, height: impl IntoLength) -> Self {
        let Ok(height) = height.length() else { return self.refused_with(Problem::NoLength { method: "height" }) };
        self.sized("height", |sizing| sizing.height = Some(height))
    }

    /// How it takes up the room in the row or column it's in.
    #[track_caller]
    #[must_use]
    pub fn flex(self, flex: Flex) -> Self {
        self.sized("flex", |sizing| sizing.flex = Some(flex))
    }

    /// The kind of the app's text its words are set in, which passes to what it holds. Of this and `.canvas(…)`, the
    /// later is the one it has.
    #[track_caller]
    #[must_use]
    pub fn typeset(self, kind: Type) -> Self {
        self.styled("typeset", |style| (style.kind, style.canvas) = (Some(kind), None))
    }

    /// Its words at medium weight, or not, which passes to what it holds.
    #[track_caller]
    #[must_use]
    pub fn emphasis(self, emphasis: bool) -> Self {
        self.styled("emphasis", |style| style.emphasis = emphasis)
    }

    /// The colour of its words and icons, which passes to what it holds.
    #[track_caller]
    #[must_use]
    pub fn ink(mut self, ink: Color) -> Self {
        if let Some(style) = self.what.style() {
            style.ink = Some(ink);
        } else if let What::Icon(icon) = &mut self.what {
            icon.ink = Some(ink);
        } else if let What::Shape(shape) = &mut self.what {
            shape.ink = ink;
        } else {
            return self.not_for("ink", INKED);
        }
        self
    }

    /// An icon's or a shape's `IconSize`, or a mark's `Size`.
    #[track_caller]
    #[must_use]
    pub fn size<S: PartSize>(mut self, size: S) -> Self {
        if !size.set(&mut self) {
            return self.not_for("size", S::goes_on());
        }
        self
    }

    /// Where a mark's workspace's pull request stands.
    #[track_caller]
    #[must_use]
    pub fn work(mut self, work: Work) -> Self {
        let What::Mark(mark) = &mut self.what else { return self.not_for("work", &["mark"]) };
        mark.work = work;
        self
    }

    /// What a decision decided, such as the question's name.
    #[track_caller]
    #[must_use]
    pub fn name(mut self, name: impl Into<String>) -> Self {
        let What::Decided(decided) = &mut self.what else { return self.not_for("name", &["decided"]) };
        decided.name = Some(name.into());
        self
    }

    #[track_caller]
    fn boxed(mut self, method: &'static str, set: impl FnOnce(&mut Boxed)) -> Self {
        let What::Box { boxed, .. } = &mut self.what else { return self.not_for(method, BOXES) };
        set(boxed);
        self
    }

    #[track_caller]
    fn sized(mut self, method: &'static str, set: impl FnOnce(&mut Sizing)) -> Self {
        let goes_on = if method == "width" {
            WIDE
        } else if method == "flex" {
            FLEXED
        } else {
            SIZED
        };
        let flexes = matches!(self.what, What::Box { .. } | What::Text(_));
        let Some(sizing) = self.what.sizing().filter(|_| method != "flex" || flexes) else {
            return self.not_for(method, goes_on);
        };
        set(sizing);
        self
    }

    /// Its words in one of the board's kinds of text, larger than the app's, for words that explain the board, such as
    /// a label under a picture, which passes to what it holds. Words that stand for the app's are `.typeset(…)`, and of
    /// the two, the later is the one it has.
    #[track_caller]
    #[must_use]
    pub fn canvas(self, kind: Canvas) -> Self {
        self.styled("canvas", |style| (style.canvas, style.kind) = (Some(kind), None))
    }

    #[track_caller]
    fn styled(mut self, method: &'static str, set: impl FnOnce(&mut TextStyle)) -> Self {
        let Some(style) = self.what.style() else { return self.not_for(method, FLEXED) };
        set(style);
        self
    }

    #[track_caller]
    fn not_for(mut self, method: &'static str, goes_on: &'static [&'static str]) -> Self {
        let part = self.what.name();
        self.refuse(Problem::NotFor { method, part, goes_on });
        self
    }

    #[track_caller]
    fn refused_with(mut self, problem: Problem) -> Self {
        self.refuse(problem);
        self
    }
}
