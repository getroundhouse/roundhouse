use std::ops::Range;
use std::rc::Rc;

use gpui_kit::{Bounds, Pixels, Point, TextLayout, point, px};

/// Each with the byte of the text it starts at. Cheap to clone.
#[derive(Clone)]
pub(crate) struct Pieces(pub(super) Rc<[Piece]>);

pub(super) struct Piece {
    pub(super) start: usize,
    pub(super) layout: TextLayout,
}

impl Piece {
    /// Where the piece ends, before the line break after it.
    pub(super) fn end(&self) -> usize {
        self.start + self.layout.len()
    }

    pub(super) fn shows(&self, bounds: Bounds<Pixels>) -> bool {
        self.layout.bounds().intersects(&bounds)
    }
}

impl Pieces {
    /// The byte lengths are known before the layouts have been measured.
    pub(crate) fn stacked(lines: Vec<(usize, TextLayout)>) -> Self {
        let mut start = 0;
        let pieces = lines.into_iter().map(|(len, layout)| {
            let piece = Piece { start, layout };
            start += len + 1;
            piece
        });
        Self(pieces.collect())
    }

    pub(crate) fn whole(layout: TextLayout) -> Self {
        Self(Rc::from([Piece { start: 0, layout }]))
    }

    /// Each of `texts`, in order, a line break apart. `lay_out` is given where the piece is in the whole text, and its
    /// text.
    pub(crate) fn lines<'a>(
        texts: impl IntoIterator<Item = &'a str>,
        mut lay_out: impl FnMut(Range<usize>, &'a str) -> TextLayout,
    ) -> Self {
        let mut start = 0;
        let pieces = texts.into_iter().map(|text| {
            let piece = Piece { start, layout: lay_out(start..start + text.len(), text) };
            start += text.len() + 1;
            piece
        });
        Self(pieces.collect())
    }

    /// A line break apart, so a place in it is where it's painted.
    pub(crate) fn lay_out(&self, said: &str) -> bool {
        let mut next = 0;
        let each = self.0.iter().all(|piece| {
            let text = piece.layout.text();
            let fits = piece.start == next && said.get(piece.start..piece.end()) == Some(text.as_str());
            next = piece.end() + 1;
            // The last piece ends where the text does, and every other with the line break before the next.
            fits && said.get(piece.end()..next).is_none_or(|after| after == "\n")
        });
        each && next == said.len() + 1
    }

    pub(in super::super) fn bounds(&self) -> Bounds<Pixels> {
        let each = self.0.iter().map(|piece| piece.layout.bounds());
        each.reduce(|all, piece| all.union(&piece)).unwrap_or_default()
    }

    pub(in super::super) fn len(&self) -> usize {
        self.0.last().map_or(0, Piece::end)
    }

    pub(in super::super) fn shows(&self, bounds: Bounds<Pixels>) -> bool {
        self.0.iter().any(|piece| piece.shows(bounds))
    }

    /// The caret's place at `byte`, and its row's height. It's at the end of the last piece for a byte past its end.
    pub(in crate::selection) fn caret(&self, byte: usize) -> (Point<Pixels>, Pixels) {
        let piece = self.0.iter().find(|piece| byte <= piece.end()).or(self.0.last());
        piece.map_or((Point::default(), Pixels::ZERO), |piece| {
            let (bounds, row) = (piece.layout.bounds(), piece.layout.line_height());
            let within = byte.saturating_sub(piece.start).min(piece.layout.len());
            (piece.layout.position_for_index(within).unwrap_or(bounds.origin), row)
        })
    }

    pub(in crate::selection) fn blocks(&self) -> Vec<Bounds<Pixels>> {
        self.0.iter().map(|piece| piece.layout.bounds()).collect()
    }

    /// A point between two pieces is across from the first row of the one below, if that shows, and otherwise on the
    /// last row of the one above, so no point finds a place in a piece an area has moved out of sight. With none
    /// showing, it's the text's start.
    pub(in super::super) fn index_for_position(&self, at: Point<Pixels>, shows: Bounds<Pixels>) -> usize {
        let showing: Vec<&Piece> = self.0.iter().filter(|piece| piece.shows(shows)).collect();
        let piece = showing.iter().find(|piece| at.y < piece.layout.bounds().bottom()).or(showing.last());
        piece.map_or(0, |piece| piece.start + nearest(&piece.layout, at))
    }

    /// A selection that starts where a line wraps is painted from the start of the row it wraps onto, since GPUI puts
    /// that place at the end of the row before.
    pub(crate) fn selected_boxes(&self, range: Range<usize>, said: &str) -> Vec<Bounds<Pixels>> {
        let spans: Vec<Span> = (self.0.iter())
            .filter(|piece| range.start <= piece.end() && piece.start <= range.end)
            .filter_map(|piece| {
                let within = range.start.max(piece.start) - piece.start..range.end.min(piece.end()) - piece.start;
                Some(span(&piece.layout, said.get(piece.start..piece.end())?, within))
            })
            .collect();
        boxes(&spans)
    }
}

/// The place nearest `at` in `layout`, as the kit finds it in a leaf of Markdown, with its private `whole_index_at`,
/// which this follows, so a kit upgrade that changes one should change both. GPUI's own
/// `TextLayout::index_for_position` gives the start of the character under a point, so a press on a character's right
/// half would select differently in plain text and Markdown.
fn nearest(layout: &TextLayout, at: Point<Pixels>) -> usize {
    let (bounds, row) = (layout.bounds(), layout.line_height());
    let lines = layout.line_layouts();
    let (mut top, mut start) = (bounds.top(), 0);
    for (ix, line) in lines.iter().enumerate() {
        // A line can wrap onto several rows.
        let height = line.size(row).height.max(row);
        if at.y < top + height || ix + 1 == lines.len() {
            let within = point(
                (at.x - bounds.left()).max(px(0.0)),
                (at.y - top).clamp(px(0.0), (height - px(1.0)).max(px(0.0))),
            );
            let (Ok(index) | Err(index)) = line.closest_index_for_position(within, row);
            return (start + index).min(layout.len());
        }
        top += height;
        // Past the line and the line break after it.
        start += line.len() + 1;
    }
    0
}

fn span(layout: &TextLayout, text: &str, range: Range<usize>) -> Span {
    let (bounds, row) = (layout.bounds(), layout.line_height());
    // GPUI has a place for every index from a text's start to its end, which `range` is within.
    let place = |index| layout.position_for_index(index).unwrap_or(bounds.origin);
    let mut start = place(range.start);
    if let Some(next) = text.get(range.clone()).and_then(|text| text.chars().next()).filter(|c| *c != '\n') {
        let after = place(range.start + next.len_utf8());
        if after.y > start.y {
            start = point(bounds.left(), after.y);
        }
    }
    Span { start, end: place(range.end), bounds, row }
}

/// `start` and `end` are the tops of the places at either end, and `row` how tall its rows are.
pub(super) struct Span {
    pub(super) start: Point<Pixels>,
    pub(super) end: Point<Pixels>,
    pub(super) bounds: Bounds<Pixels>,
    pub(super) row: Pixels,
}

/// One that goes on into the next reaches the right edge of its last row, and the space down to the next is filled.
pub(super) fn boxes(spans: &[Span]) -> Vec<Bounds<Pixels>> {
    let mut boxes = Vec::new();
    for (ix, span) in spans.iter().enumerate() {
        let next = spans.get(ix + 1);
        let end = if next.is_some() { point(span.bounds.right(), span.end.y) } else { span.end };
        boxes.extend(highlight(span.start, end, span.bounds, span.row));
        if let Some(next) = next {
            boxes.push(Bounds::from_corners(span.bounds.bottom_left(), point(span.bounds.right(), next.bounds.top())));
        }
    }
    boxes.retain(|bounds| bounds.size.height > Pixels::ZERO);
    boxes
}

pub(super) fn highlight(
    start: Point<Pixels>,
    end: Point<Pixels>,
    bounds: Bounds<Pixels>,
    row: Pixels,
) -> Vec<Bounds<Pixels>> {
    if start.y == end.y {
        return vec![Bounds::from_corners(start, Point::new(end.x, end.y + row))];
    }
    let first = Bounds::from_corners(start, Point::new(bounds.right(), start.y + row));
    let between = Bounds::from_corners(Point::new(bounds.left(), start.y + row), Point::new(bounds.right(), end.y));
    let last = Bounds::from_corners(Point::new(bounds.left(), end.y), Point::new(end.x, end.y + row));
    [first, between, last].into_iter().filter(|bounds| bounds.size.height > Pixels::ZERO).collect()
}
