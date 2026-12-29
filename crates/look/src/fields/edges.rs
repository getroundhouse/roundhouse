use gpui_kit::component::input::InputState;
use gpui_kit::{
    Bounds, Entity, Hsla, IntoElement, Pixels, Styled as _, canvas, fill, linear_color_stop, linear_gradient, point, px,
};

use crate::{Space, Strength, colors};

/// Paint after the input so the scroll offset and selection come from the same frame as the text.
pub(super) fn fade(input: Entity<InputState>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, (), window, cx| {
            let input = input.read(cx);
            let bounds = input.input_bounds();
            let [left, right] = widths(input, bounds);
            let c = colors(cx);
            let background = c.pane.blend(Strength::Strong.of(c.control_edge));
            for (start, width, angle) in [(bounds.left(), left, 90.0), (bounds.right() - right, right, 270.0)] {
                if width <= px(0.0) {
                    continue;
                }
                let edge = Bounds::from_corners(point(start, bounds.top()), point(start + width, bounds.bottom()));
                let gradient = linear_gradient(
                    angle,
                    linear_color_stop(background, 0.0),
                    linear_color_stop(Hsla { a: 0.0, ..background }, 1.0),
                );
                window.paint_quad(fill(edge, gradient));
            }
        },
    )
    .absolute()
    .size_full()
}

fn widths(input: &InputState, bounds: Bounds<Pixels>) -> [Pixels; 2] {
    let offset = input.scroll_offset().x;
    let width = bounds.size.width;
    let limit = Space::XLarge.size().min(width / 2.0);
    let mut left = if offset < px(0.0) { limit } else { px(0.0) };
    let mut right = if offset + input.text_width() > width { limit } else { px(0.0) };
    // The kit has already scrolled the selection. Only its visible endpoints need room.
    if let Some(selection) = input.range_to_bounds(&input.selected_range()) {
        for x in [selection.left(), selection.right()] {
            let x = x - bounds.left();
            if x >= px(0.0) && x <= width {
                left = left.min(x - Space::XSmall.size()).max(px(0.0));
                right = right.min(width - x - Space::XSmall.size()).max(px(0.0));
            }
        }
    }
    [left, right]
}
