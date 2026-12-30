//! The app's list rather than the kit's, which can't build a row drawn away from its place, such as one sliding out of
//! sight. Every row's height is known before it's built, so nothing is measured.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::{
    AnyElement, AvailableSpace, Context, Entity, IntoElement, Pixels, Render, Styled as _, Window, canvas, point, size,
};

/// A row given less room than it takes is drawn whole all the same, so one that's cut short clips itself.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Drawn {
    pub(crate) top: Pixels,
    pub(crate) height: Pixels,
    /// Drawn above the other rows, as one being dragged past them is.
    pub(crate) above: bool,
}

/// The rows in a box that scrolls. `build` makes those in sight, which it's given by their indices in `drawn`.
pub(crate) fn rows<V: Render>(
    view: Entity<V>,
    drawn: Rc<[Drawn]>,
    end: Pixels,
    build: impl FnOnce(&mut V, &[usize], &mut Window, &mut Context<V>) -> Vec<AnyElement> + 'static,
) -> impl IntoElement {
    canvas(
        move |bounds, window, cx| {
            // What can be seen is what the box that scrolls lets through, which is the window's mask here.
            let sight = window.content_mask().bounds;
            let in_sight = in_sight(&drawn, bounds.top(), &(sight.top()..sight.bottom()));
            let mut rows = view.update(cx, |view, cx| build(view, &in_sight, window, cx));
            for (row, &at) in rows.iter_mut().zip(&in_sight) {
                let Drawn { top, height, .. } = drawn[at];
                let room = size(AvailableSpace::Definite(bounds.size.width), AvailableSpace::Definite(height));
                row.prepaint_as_root(point(bounds.left(), bounds.top() + top), room, window, cx);
            }
            rows
        },
        |_, rows, window, cx| {
            for mut row in rows {
                row.paint(window, cx);
            }
        },
    )
    .flex_none()
    .w_full()
    .h(end)
}

/// The rows in sight, in the order they're drawn: as listed, but for those drawn above the others, which come after
/// them.
fn in_sight(drawn: &[Drawn], top: Pixels, sight: &Range<Pixels>) -> Vec<usize> {
    let shows = |row: &Drawn| {
        let from = top + row.top;
        row.height > Pixels::ZERO && from < sight.end && from + row.height > sight.start
    };
    let (above, under): (Vec<usize>, Vec<usize>) =
        (0..drawn.len()).filter(|&at| shows(&drawn[at])).partition(|&at| drawn[at].above);
    [under, above].concat()
}

#[cfg(test)]
mod tests {
    use gpui_kit::px;

    use super::{Drawn, in_sight};

    fn drawn(top: f32, height: f32) -> Drawn {
        Drawn { top: px(top), height: px(height), above: false }
    }

    #[test]
    fn only_the_rows_drawn_where_they_can_be_seen_are_built_in_whatever_order_theyre_listed() {
        // Scrolled 100px down a window 200px tall, whose top is 50px down the window.
        let (top, sight) = (px(-50.0), px(50.0)..px(250.0));
        let drawn = [
            drawn(0.0, 40.0),   // Above what's in sight.
            drawn(60.0, 40.0),  // Ends exactly where it starts.
            drawn(61.0, 40.0),  // Its last pixel shows.
            drawn(500.0, 40.0), // Listed here, and drawn far below.
            drawn(299.0, 40.0), // Its first pixel shows.
            drawn(300.0, 40.0), // Starts exactly where it ends.
            drawn(150.0, 0.0),  // In sight, with no room.
        ];

        assert_eq!(in_sight(&drawn, top, &sight), [2, 4]);
    }

    #[test]
    fn a_row_above_the_others_is_drawn_after_them_wherever_its_listed() {
        let sight = px(0.0)..px(200.0);
        let above = |top: f32| Drawn { above: true, ..drawn(top, 40.0) };
        let drawn = [drawn(0.0, 40.0), above(20.0), above(900.0), drawn(40.0, 40.0), above(60.0), drawn(80.0, 40.0)];

        assert_eq!(in_sight(&drawn, px(0.0), &sight), [0, 3, 5, 1, 4]);
    }
}
