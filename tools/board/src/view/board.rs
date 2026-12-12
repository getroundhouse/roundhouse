use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Context, Div, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Point,
    Render, Size, Styled as _, TestSupportExt as _, Window, div, px,
};
use look::{Colors, DrawnFor as _, Space};

use super::canvas::{COLUMN_GAP, MARGIN, SECTION_GAP};
use super::measured::holding;
use super::nodes::{frame, node};
use super::parts::{Named, head, note_box, rail, section};
use super::pins::Pins;
use super::question::{option_alone, question};
use crate::id::Id;
use crate::model::{
    Address, Board, BoxKind, Boxed, Build, Decided, DrawnAt, Element, Node, Part, Question, Scope, Status, Step,
    elements, find, scopes_around,
};
use crate::outline::Checked;

/// What's drawn, which the window is measured by.
pub(crate) const DRAWN: &str = "board";
/// How big a note's dot is across.
const DOT: f32 = 6.0;

/// A board as the app draws it, on `pane` edge to edge: its head and its parts down a column, as they're written or
/// as its rows, columns and grids set them out, and the rail at the column's top right unless the board places it.
/// The board is made again for each frame, since a component's builder is used up as it's drawn.
pub(crate) struct BoardView {
    board: Checked,
    pins: Pins,
    /// The element drawn alone, rather than the board, such as a sheet compared with the gallery's.
    only: Option<Id>,
    /// Where the window's top left is on the board, for a board drawn a piece at a time.
    from: Point<Pixels>,
    /// The board's size, given when it's drawn a piece at a time, so each piece is laid out as the whole was.
    size: Option<Size<Pixels>>,
}

impl BoardView {
    pub(crate) fn new(board: Checked, pins: Pins, only: Option<Id>) -> Self {
        BoardView { board, pins, only, from: Point::default(), size: None }
    }

    /// Drawn with the window's top left at `from` on the board, which is `size`.
    #[must_use]
    pub(crate) fn from(mut self, from: Point<Pixels>, size: Size<Pixels>) -> Self {
        (self.from, self.size) = (from, Some(size));
        self
    }

    fn whole(&self, board: &Board, window: &mut Window, cx: &mut App) -> AnyElement {
        let colors = look::colors(cx).clone();
        let head_at = Address(vec![Step::Head]);
        let mut column = vec![(Some(head_at.clone()), head(board, &head_at, &colors, window))];
        let mut over = Vec::new();
        for (index, each) in board.parts.iter().enumerate() {
            let address = Address(vec![Step::Part(index)]);
            let in_a_column = matches!(each, Part::Note(_)) && self.pins.in_a_column(&address);
            if in_a_column {
                continue;
            }
            let Some(drawn) = self.part(board, each, &address, Named::Beside, window, cx) else { continue };
            if at_a_point(each) { over.push((Some(address), drawn)) } else { column.push((Some(address), drawn)) }
        }
        let column = holding(v_flex().gap(px(SECTION_GAP)), column).into_any_element();
        let mut row = vec![(None, column)];
        if !has_rail(&board.parts) && !settled(board) {
            row.push((Some(Address(vec![Step::Rail])), rail(board, None, &colors, window)));
        }
        let row = holding(h_flex().items_start().gap(Space::XXLarge), row).into_any_element();
        let mut drawn = vec![(None, row)];
        drawn.extend(over);
        self.ground(drawn, &colors)
    }

    /// On `pane`, with what's placed at a point and the notes' lines over it.
    fn ground(&self, drawn: Vec<(Option<Address>, AnyElement)>, colors: &Colors) -> AnyElement {
        let extent = self.pins.placed.as_ref().map(|placed| placed.extent);
        let ground = v_flex().relative().items_start().p(px(MARGIN)).bg(colors.pane).text_color(colors.text);
        let ground = match extent {
            Some(extent) => ground.min_w(extent.width).min_h(extent.height),
            None => ground,
        };
        holding(ground, drawn).children(self.lines(colors)).into_any_element()
    }

    fn lines(&self, colors: &Colors) -> Vec<AnyElement> {
        let Some(placed) = &self.pins.placed else { return Vec::new() };
        let mut drawn = Vec::new();
        for line in &placed.lines {
            for &(from, to) in &line.segments {
                let (left, top) = (from.x.min(to.x), from.y.min(to.y));
                let (width, height) = ((from.x - to.x).abs().max(look::EDGE), (from.y - to.y).abs().max(look::EDGE));
                drawn.push(div().absolute().left(left).top(top).w(width).h(height).bg(colors.brand).into_any_element());
            }
            let dot = div()
                .absolute()
                .left(line.dot.x - px(DOT / 2.0))
                .top(line.dot.y - px(DOT / 2.0))
                .size(px(DOT))
                .rounded_full()
                .bg(colors.brand);
            drawn.push(dot.into_any_element());
        }
        drawn
    }

    fn part(
        &self,
        board: &Board,
        each: &Part,
        at: &Address,
        named: Named,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let colors = look::colors(cx).clone();
        Some(match each {
            Part::Section(each) => section(each, at, &self.pins, named, window, cx),
            Part::Question(each) => question(each, at, &self.pins, window, cx),
            Part::Note(note) => note_box(note, at, &colors, window),
            Part::Rail(_) if settled(board) => return None,
            Part::Rail(each) => rail(board, Some(each), &colors, window),
            Part::Arranged(arranged) => {
                let sections = arranged.parts.iter().any(Part::holds_a_section);
                let named = if sections && side_by_side(arranged.frame.kind) { Named::Above } else { named };
                let parts = arranged
                    .parts
                    .iter()
                    .enumerate()
                    .filter_map(|(index, each)| {
                        let address = at.then(Step::Part(index));
                        let drawn = self.part(board, each, &address, named, window, cx)?;
                        Some((Some(address), drawn))
                    })
                    .collect();
                let laid = frame(&arranged.frame, window, cx);
                let laid = if sections { sections_apart(laid, &arranged.frame) } else { laid };
                holding(laid, parts).into_any_element()
            }
            Part::Decided(_) => return None,
        })
    }

    /// The element with the ID `only`, alone: a node as it is, at its own size, and a part on the board's ground.
    fn alone(&self, board: &Board, id: &Id, window: &mut Window, cx: &mut App) -> AnyElement {
        let colors = look::colors(cx).clone();
        let Some(walked) = find(board, id) else { return div().into_any_element() };
        let address = walked.address.clone();
        let drawn = match walked.element {
            // Drawn for the value of each copy of `each` it's in, as it is on the board.
            Element::Node(each) => {
                let on_the_ground = matches!(each, Node::Group(_));
                let (each, at, pins) = (each.clone(), address.clone(), self.pins.clone());
                let build: Build = Box::new(move |window, cx| node(&each, &at, &pins, window, cx));
                let drawn = Scope::all_around(scopes_around(board, &address), build)(window, cx);
                if !on_the_ground {
                    return drawn;
                }
                drawn
            }
            Element::Section(each) => section(each, &address, &self.pins, named_at(board, &address), window, cx),
            Element::Question(each) => question(each, &address, &self.pins, window, cx),
            Element::Choice(each) => option_alone(board, each, &address, &self.pins, window, cx),
            Element::Note(note) => note_box(note, &address, &colors, window),
            Element::Rail(each) => rail(board, Some(each), &colors, window),
            Element::Arranged(arranged) => {
                let part = Part::Arranged(arranged.clone());
                let named = named_at(board, &address);
                self.part(board, &part, &address, named, window, cx).unwrap_or_else(|| div().into_any_element())
            }
        };
        self.ground(vec![(Some(address), drawn)], &colors)
    }
}

/// How a section at `address` is named, as the arrangements round it set it out.
fn named_at(board: &Board, address: &Address) -> Named {
    let beside = elements(board).into_iter().any(|walked| {
        let Element::Arranged(arranged) = walked.element else { return false };
        walked.address.holds(address)
            && side_by_side(arranged.frame.kind)
            && arranged.parts.iter().any(Part::holds_a_section)
    });
    if beside { Named::Above } else { Named::Beside }
}

/// Whether it sets what it holds side by side.
fn side_by_side(kind: BoxKind) -> bool {
    match kind {
        BoxKind::Across => true,
        BoxKind::Grid(columns) => columns > 1,
        BoxKind::Stack | BoxKind::Panel | BoxKind::Rule | BoxKind::Each { .. } => false,
    }
}

/// Sections set out as the board sets them, where it doesn't say otherwise: side by side with their tops level and a
/// column's gap apart, and one under another a section's gap apart.
fn sections_apart(laid: Div, boxed: &Boxed) -> Div {
    let laid = match (boxed.kind, boxed.layout.align) {
        (BoxKind::Across, None) => laid.items_start(),
        _ => laid,
    };
    if boxed.layout.gap.is_some() {
        return laid;
    }
    match boxed.kind {
        BoxKind::Across => laid.gap(px(COLUMN_GAP)),
        BoxKind::Grid(_) => laid.gap_x(px(COLUMN_GAP)).gap_y(px(SECTION_GAP)),
        BoxKind::Stack | BoxKind::Panel | BoxKind::Rule | BoxKind::Each { .. } => laid.gap(px(SECTION_GAP)),
    }
}

/// Whether it's placed at a point, rather than in the flow.
fn at_a_point(part: &Part) -> bool {
    match part {
        Part::Section(section) => section.sizing.at.is_some(),
        Part::Question(question) => question.sizing.at.is_some(),
        Part::Note(note) => note.at.is_some(),
        Part::Rail(rail) => rail.sizing.at.is_some(),
        Part::Arranged(arranged) => arranged.frame.sizing.at.is_some(),
        Part::Decided(_) => false,
    }
}

/// Whether the board is ready with nothing open, so it has no rail. A ready board keeps no Decided log, so there's
/// nothing else for its rail to list.
fn settled(board: &Board) -> bool {
    board.status == Status::Ready && questions(board).is_empty()
}

fn has_rail(parts: &[Part]) -> bool {
    parts.iter().any(|part| match part {
        Part::Rail(_) => true,
        Part::Arranged(arranged) => has_rail(&arranged.parts),
        Part::Section(_) | Part::Question(_) | Part::Note(_) | Part::Decided(_) => false,
    })
}

impl Render for BoardView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let view = BoardView {
            board: self.board.clone(),
            pins: self.pins.clone(),
            only: self.only.clone(),
            from: self.from,
            size: self.size,
        };
        // Drawn for the board's width, not the width of the window it's measured in, so a piece of it drawn in a
        // narrower window is laid out as the whole was. What's drawn for another width says so, with `each`.
        let drawn = DrawnAt::BOARD.width.around(move |window, cx| {
            let board = view.board.board();
            match &view.only {
                Some(id) => view.alone(&board, id, window, cx),
                None => view.whole(&board, window, cx),
            }
        });
        let measured = div().id(ElementId::Name(DRAWN.into())).test_support().flex_none();
        let measured = match self.size {
            Some(size) => measured.w(size.width).h(size.height).ml(-self.from.x).mt(-self.from.y),
            None => measured,
        };
        // Laid out in a row, so it's as wide as it needs, however wide the window it's measured in.
        h_flex().size_full().items_start().child(measured.child(drawn))
    }
}

pub(super) fn questions(board: &Board) -> Vec<&Question> {
    let mut found = Vec::new();
    every(&board.parts, &mut |part| {
        if let Part::Question(question) = part {
            found.push(question);
        }
    });
    found
}

pub(super) fn decisions(board: &Board) -> Vec<&Decided> {
    let mut found = Vec::new();
    every(&board.parts, &mut |part| {
        if let Part::Decided(decided) = part {
            found.push(decided);
        }
    });
    found
}

/// Each part, in the order it's written, in arrangements too.
fn every<'a>(parts: &'a [Part], each: &mut impl FnMut(&'a Part)) {
    for part in parts {
        each(part);
        if let Part::Arranged(arranged) = part {
            every(&arranged.parts, each);
        }
    }
}
