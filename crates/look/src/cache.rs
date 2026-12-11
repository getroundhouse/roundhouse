//! A cache's mark is a wedge, rather than a bar or a ring, so it can't be taken for the context's.

use std::f32::consts::TAU;

use gpui_kit::base::plot::shape::{Arc, ArcData};
use gpui_kit::{
    App, BorderStyle, Bounds, Corners, Edges, Hsla, IntoElement, ParentElement as _, Pixels, Point, RenderOnce,
    Styled as _, Window, canvas, div, point, px, quad, size, transparent_black,
};

use crate::colors::Strength;
use crate::dimensions::Reach;
use crate::fan;

const MINUTE_MS: i64 = 60_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CacheMark {
    /// The share of its time it has left, from 0 to 1.
    Left(f32),
    Clock,
}

/// As small text is tall, so a wedge of a quarter or less can still be seen, and taller on a handheld by as much as the
/// text beside it is.
const fn across(reach: Reach) -> Pixels {
    match reach {
        Reach::Desk => px(11.0),
        Reach::Handheld => px(14.0),
    }
}

pub fn cache_mark(mark: CacheMark, color: Hsla) -> impl IntoElement {
    Mark { mark, color }
}

#[derive(IntoElement)]
struct Mark {
    mark: CacheMark,
    color: Hsla,
}

impl RenderOnce for Mark {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let Mark { mark, color } = self;
        let drawn = canvas(
            |bounds: Bounds<Pixels>, _: &mut Window, _: &mut App| bounds,
            move |_, bounds, window, _| {
                let radius = bounds.size.width.min(bounds.size.height) / 2.0;
                let center = bounds.center();
                match mark {
                    CacheMark::Left(left) => {
                        fan::disc(window, center, radius, Strength::Medium.of(color));
                        let left = left.clamp(0.0, 1.0);
                        if left > 0.0 {
                            let wedge = Arc::new().inner_radius(0.0).outer_radius(radius.as_f32());
                            wedge.paint(&ArcData::new(&(), 0, left, 0.0, left * TAU), color, &bounds, window);
                        }
                    }
                    CacheMark::Clock => clock(window, center, radius, color),
                }
            },
        )
        .size_full();
        div().flex_none().size(across(Reach::of(window))).child(drawn)
    }
}

fn clock(window: &mut Window, center: Point<Pixels>, radius: Pixels, color: Hsla) {
    let line = (radius / 5.0).max(px(1.0));
    fan::ring(window, center, radius, line, color);
    let hand = |from: Point<Pixels>, to: Point<Pixels>| {
        let reach = size(to.x - from.x, to.y - from.y);
        quad(
            Bounds::new(from, reach),
            Corners::all(line / 2.0),
            color,
            Edges::all(px(0.0)),
            transparent_black(),
            BorderStyle::default(),
        )
    };
    let half = line / 2.0;
    let up = radius * 0.55;
    let across = radius * 0.45;
    window.paint_quad(hand(point(center.x - half, center.y - up), point(center.x + half, center.y + half)));
    window.paint_quad(hand(point(center.x - half, center.y - half), point(center.x + across, center.y + half)));
}

/// In whole minutes rounded up, so it never says a minute it hasn't got left is gone, and never "0 min" while it's
/// warm.
pub fn minutes_left(left_ms: i64) -> String {
    format!("{} min", (left_ms.max(1) + MINUTE_MS - 1) / MINUTE_MS)
}

pub fn expires_in(left_ms: i64) -> String {
    format!("Cache expires in {}", minutes_left(left_ms))
}

/// When what's said of a cache next changes, so it's drawn again then and not before. `None` once it has expired.
pub fn next_minute_in_ms(left_ms: i64) -> Option<i64> {
    let part = left_ms % MINUTE_MS;
    (left_ms > 0).then_some(if part == 0 { MINUTE_MS } else { part })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_left_is_in_whole_minutes_rounded_up() {
        assert_eq!(minutes_left(42 * MINUTE_MS), "42 min");
        assert_eq!(minutes_left(41 * MINUTE_MS + 1), "42 min");
        assert_eq!(minutes_left(1), "1 min");
        assert_eq!(minutes_left(0), "1 min", "said only while it's warm");
    }

    #[test]
    fn what_is_said_changes_as_a_whole_minute_goes_and_not_once_it_has_expired() {
        assert_eq!(next_minute_in_ms(42 * MINUTE_MS), Some(MINUTE_MS));
        assert_eq!(next_minute_in_ms(41 * MINUTE_MS + 300), Some(300));
        assert_eq!(next_minute_in_ms(0), None);
    }
}
