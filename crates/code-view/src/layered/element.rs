use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use gpui_kit::base::input::EditorState;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, ContentMask, DispatchPhase, Display, Element, ElementId, Entity, EntityId,
    FlexDirection, GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId, InteractiveElement as _, IntoElement,
    LayoutId, MouseMoveEvent, ParentElement as _, Pixels, Point, Size, Style, Styled as _, Window, div, px, relative,
    size,
};

use super::{DrawRows, Layer, LineControl};
use crate::feed::{Feed, Height, Heights, Rows, Tint};

/// One editor, and what's drawn over it.
pub(crate) struct Drawn {
    pub(crate) editor: Entity<EditorState>,
    /// The editor as it's drawn, as wide as its share of the room.
    pub(crate) element: AnyElement,
    pub(crate) feed: Rc<Feed>,
    pub(crate) heights: Rc<RefCell<Heights>>,
    pub(crate) control: Option<LineControl>,
}

/// One or two editors side by side, with the rows the host draws over the blank rows each keeps for them, across
/// both where both keep them, and the control over the lines that show one.
pub(crate) struct Layered {
    sides: Vec<Drawn>,
    rows: Option<DrawRows>,
    layer: Rc<RefCell<Layer>>,
    /// What's drawn again as the pointer moves to another line.
    view: EntityId,
    line_height: Pixels,
    /// The side that leads as the sides scroll, unless one was scrolled since the last frame: the one with the
    /// keyboard, or that had it last.
    leading: usize,
}

pub(crate) struct Placed {
    rows: Vec<AnyElement>,
    /// Each by the side it's on, in whose namespace it's drawn.
    controls: Vec<(usize, AnyElement)>,
    hitbox: Hitbox,
}

impl Layered {
    pub(crate) fn new(
        sides: Vec<Drawn>,
        rows: Option<DrawRows>,
        layer: Rc<RefCell<Layer>>,
        view: EntityId,
        line_height: Pixels,
        leading: usize,
    ) -> Self {
        Self { sides, rows, layer, view, line_height, leading }
    }

    /// Each row drawn at its content's height is measured where it hasn't been at this width, and the editors whose
    /// blank rows for it change are asked for them again before they lay out.
    fn measure(&self, width: Pixels, gutter: Pixels, window: &mut Window, cx: &mut App) {
        let Some(draw) = &self.rows else { return };
        let keys: BTreeSet<u64> = self.sides.iter().flat_map(|side| content_rows(&side.feed)).collect();
        let mut layer = self.layer.borrow_mut();
        layer.measured.retain(|key, _| keys.contains(key));
        let mut changed = vec![false; self.sides.len()];
        for key in keys {
            let measured = layer.measured.get(&key).filter(|(at, _)| *at == width);
            let height = if let Some((_, height)) = measured {
                *height
            } else {
                let room = size(AvailableSpace::Definite(width), AvailableSpace::MinContent);
                let height = draw(key, gutter, window, cx).layout_as_root(room, window, cx).height;
                layer.measured.insert(key, (width, height));
                height
            };
            let lines = lines_for(height, self.line_height);
            let Some(first) = self.sides.first() else { return };
            if first.heights.borrow_mut().set(key, lines) {
                for (side, changed) in self.sides.iter().zip(&mut changed) {
                    *changed |= content_rows(&side.feed).any(|has| has == key);
                }
            }
        }
        drop(layer);
        for (side, _) in self.sides.iter().zip(changed).filter(|(_, changed)| *changed) {
            side.editor.update(cx, EditorState::refresh_spacers);
        }
    }

    /// The sides scroll as one: the one that leads lays out first, and the others go where it went, down and
    /// sideways, before they lay out, so they're level in the same frame whatever moved it: the wheel, a scrollbar,
    /// the caret, a match shown, or its spacers and lines changing as it keeps its place. A side scrolled since the
    /// last frame leads, or else the one with the keyboard, or one told to. Each scrolls sideways as far as the widest
    /// does, given how wide the others' text was as they last laid out.
    fn prepaint_sides(&mut self, window: &mut Window, cx: &mut App) {
        let mut layer = self.layer.borrow_mut();
        let now: Vec<(Point<Pixels>, f64)> = self.sides.iter().map(|side| scrolled_to(&side.editor, cx)).collect();
        layer.scrolled.resize(self.sides.len(), None);
        let moved: Vec<usize> =
            (0..self.sides.len()).filter(|ix| layer.scrolled[*ix].is_some_and(|was| !same(was, now[*ix]))).collect();
        let told = layer.lead.take().filter(|side| *side < self.sides.len());
        let leading = match moved.as_slice() {
            [only] => *only,
            _ => told.unwrap_or(if layer.scrolled.get(self.leading).copied().flatten().is_some() {
                self.leading
            } else {
                0
            }),
        };
        let mut widths: Vec<Pixels> = self.sides.iter().map(|side| side.editor.read(cx).text_width()).collect();
        let order = std::iter::once(leading).chain((0..self.sides.len()).filter(|ix| *ix != leading));
        let mut led = None;
        for ix in order {
            let side = &mut self.sides[ix];
            let others = widths.iter().enumerate().filter(|(other, _)| *other != ix).map(|(_, width)| *width);
            let least = others.max().unwrap_or_default();
            side.editor.update(cx, |editor, cx| {
                editor.set_least_text_width(least);
                // The one that leads keeps its place as rows change above it, and the others go where it went.
                editor.set_keeps_its_view_as_spacers_change(ix == leading);
                // Always, as a scroll set on this side may still be waiting for its layout, which this replaces.
                if let Some((at, y)) = led {
                    editor.set_scroll_offset(at, cx);
                    editor.set_scroll_y_f64(y, cx);
                }
            });
            side.element.prepaint(window, cx);
            widths[ix] = side.editor.read(cx).text_width();
            let after = scrolled_to(&side.editor, cx);
            led = led.or(Some(after));
            layer.scrolled[ix] = Some(after);
        }
    }

    /// The rows each editor kept room for, as one across both editors where both did.
    fn place_rows(&self, gutter: Pixels, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
        let Some(draw) = &self.rows else { return Vec::new() };
        let mut kept: Vec<(u64, Bounds<Pixels>)> = Vec::new();
        for side in &self.sides {
            for (key, bounds) in side.editor.read(cx).spacers_in_view() {
                match kept.iter_mut().find(|(other, _)| *other == key) {
                    Some((_, room)) => *room = room.union(&bounds),
                    None => kept.push((key, bounds)),
                }
            }
        }
        let rows = kept.into_iter().map(|(key, room)| {
            // Over the editor, which still takes the wheel under it.
            let row = div().size_full().block_mouse_except_scroll().child(draw(key, gutter, window, cx));
            let mut row = row.into_any_element();
            row.prepaint_as_root(room.origin, definite(room.size), window, cx);
            row
        });
        rows.collect()
    }

    /// The control over the gutter of each line in view, showing on the line the pointer is over and on marked lines.
    fn place_controls(&self, window: &mut Window, cx: &mut App) -> Vec<(usize, AnyElement)> {
        let hovered = self.layer.borrow().hovered;
        let mut controls = Vec::new();
        for (ix, side) in self.sides.iter().enumerate() {
            let Some(control) = &side.control else { continue };
            let editor = side.editor.read(cx);
            let (Some(in_view), Some(gutter)) = (editor.visible_row_range(), editor.text_origin_offset()) else {
                continue;
            };
            let tints = &side.feed.tints;
            let first = tints.partition_point(|(line, _)| *line < in_view.start);
            let tinted = tints[first..].iter().take_while(|(line, _)| *line < in_view.end);
            let marked: Vec<usize> = tinted.filter(|(_, tint)| *tint == Tint::Marked).map(|(line, _)| *line).collect();
            let rows: Vec<(usize, Bounds<Pixels>)> =
                in_view.filter_map(|line| Some((line, editor.row_bounds(line)?))).collect();
            for (line, row) in rows {
                let shown = hovered == Some((ix, line)) || marked.contains(&line);
                let Some(mut drawn) = control(ix, line, shown, window, cx) else { continue };
                window.with_element_namespace(side_id(ix), |window| {
                    drawn.prepaint_as_root(row.origin, definite(size(gutter, row.size.height)), window, cx);
                });
                controls.push((ix, drawn));
            }
        }
        controls
    }

    /// The line the pointer is over follows it, and what's drawn is drawn again when it moves to another.
    fn follow_the_pointer(&self, hitbox: Hitbox, window: &mut Window) {
        let (layer, view) = (self.layer.clone(), self.view);
        let editors: Vec<Entity<EditorState>> = self.sides.iter().map(|side| side.editor.clone()).collect();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            let over = |(ix, editor): (usize, &Entity<EditorState>)| {
                let hit = editor.read(cx).hit_test(event.position).filter(|hit| !hit.spacer)?;
                Some((ix, hit.row?))
            };
            let hovered = hitbox.is_hovered(window).then(|| editors.iter().enumerate().find_map(over)).flatten();
            if layer.borrow().hovered != hovered {
                layer.borrow_mut().hovered = hovered;
                cx.notify(view);
            }
        });
    }
}

/// What a side's controls are drawn under, as GPUI keeps an element's state by its id and the ids it's under.
fn side_id(side: usize) -> ElementId {
    ("side", side).into()
}

fn content_rows(feed: &Feed) -> impl Iterator<Item = u64> + '_ {
    feed.between.iter().filter_map(|between| match between.rows {
        Rows::Drawn { key, height: Height::Content } => Some(key),
        Rows::Drawn { height: Height::Lines(_), .. } | Rows::Filler(_) => None,
    })
}

/// As many whole lines as `height` needs, and at least one.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a row is a few hundred lines at most")]
fn lines_for(height: Pixels, line_height: Pixels) -> usize {
    ((height / line_height).ceil() as usize).max(1)
}

fn scrolled_to(editor: &Entity<EditorState>, cx: &App) -> (Point<Pixels>, f64) {
    let editor = editor.read(cx);
    (editor.scroll_offset(), editor.scroll_y_f64())
}

/// Whether two places it's scrolled to are the same, as one copied from the other is.
#[expect(clippy::float_cmp, reason = "a side that follows is given the very value it's compared with")]
fn same(one: (Point<Pixels>, f64), other: (Point<Pixels>, f64)) -> bool {
    one.0.x == other.0.x && one.1 == other.1
}

fn definite(room: Size<Pixels>) -> Size<AvailableSpace> {
    size(AvailableSpace::Definite(room.width), AvailableSpace::Definite(room.height))
}

impl Element for Layered {
    type RequestLayoutState = ();
    type PrepaintState = Placed;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let sides: Vec<LayoutId> = self.sides.iter_mut().map(|side| side.element.request_layout(window, cx)).collect();
        let mut style = Style { display: Display::Flex, flex_direction: FlexDirection::Row, ..Style::default() };
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        style.min_size.height = px(0.).into();
        style.min_size.width = px(0.).into();
        (window.request_layout(style, sides, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Placed {
        // Under the rows, which keep the pointer from the editor and from the line beneath them.
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let gutter = self.sides.first().and_then(|side| side.editor.read(cx).text_origin_offset()).unwrap_or_default();
        self.measure(bounds.size.width, gutter, window, cx);
        self.prepaint_sides(window, cx);
        window.with_content_mask(Some(ContentMask { bounds }), |window| Placed {
            rows: self.place_rows(gutter, window, cx),
            controls: self.place_controls(window, cx),
            hitbox,
        })
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        placed: &mut Placed,
        window: &mut Window,
        cx: &mut App,
    ) {
        for side in &mut self.sides {
            side.element.paint(window, cx);
        }
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for row in &mut placed.rows {
                row.paint(window, cx);
            }
            for (ix, control) in &mut placed.controls {
                window.with_element_namespace(side_id(*ix), |window| control.paint(window, cx));
            }
        });
        self.follow_the_pointer(placed.hitbox.clone(), window);
    }
}
