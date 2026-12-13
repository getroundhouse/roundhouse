//! The full project laid out at once, and the country behind one visit.
use gpui_kit::component::h_flex;
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, canvas, div, point, px};
use look::{Colors, Corner, Shaped as _, Space, Strength, Type, Typeset as _};

use super::drawing::{Position, dot, label, marker, segment, stroke, xy};
use super::visits::{FIRST_SANTS, LAST, Location, location, station};
use crate::stations::land;

fn project((lat, lon): Location) -> Position {
    let across = lon * 2.98 * (1.0 - 0.31 * (lat / 90.0).powi(2));
    xy(560.0 + across, 290.0 - lat * 3.15)
}

pub(super) fn world(window: &Window, cx: &App) -> Div {
    let c = look::colors(cx);
    let drawing = canvas(
        |_, _, _| {},
        |bounds, (), w, cx| {
            let origin = bounds.origin;
            let c = look::colors(cx);
            grid(origin, w, c);
            w.paint_layer(|w| {
                land((0.0, 0.0), (90.0, 180.0), |(lat, lon), country| {
                    if (lat * 5.0 - 0.5).round() % 6.0 != 0.0 || (lon * 3.5).round() % 4.0 != 0.0 {
                        return;
                    }
                    let p = project((lat, lon));
                    let fade = (f32::from((p.y - px(24.0)).min(px(491.0) - p.y)) / 42.0).clamp(0.0, 1.0);
                    let ink = if country == b"ES" {
                        c.current
                    } else {
                        Strength::XStrong.of_fading(c.text_muted, fade * 0.9)
                    };
                    dot(w, p + origin, 1.15, ink);
                });
            });
            for i in 1..=LAST {
                connect(i, origin, w, c);
            }
            for i in 0..=LAST {
                if i != FIRST_SANTS {
                    marker(w, origin + project(location(i)), c, i == LAST, 0.35);
                }
            }
        },
    )
    .size_full();
    let mut panel = div().relative().size_full().overflow_hidden().child(drawing);
    for (i, offset) in [
        (0, xy(12.0, -12.0)),
        (1, xy(11.0, 10.0)),
        (2, xy(-92.0, 15.0)),
        (4, xy(10.0, -4.0)),
        (5, xy(-98.0, 0.0)),
        (6, xy(-124.0, 9.0)),
        (LAST, xy(-152.0, -1.0)),
    ] {
        let p = project(location(i)) + offset;
        let text = if i == LAST { "04 · 08".to_string() } else { format!("{:02}", i + 1) };
        let tag = h_flex()
            .absolute()
            .left(p.x)
            .top(p.y - px(12.0))
            .h(px(24.0))
            .gap(Space::Small)
            .px(Space::Small)
            .corners(Corner::Control)
            .bg(c.pane)
            .whitespace_nowrap()
            .child(div().typeset_code(window, cx).text_color(c.current).child(text))
            .child(div().typeset(Type::Detail, window).emphasis().child(station(i).place));
        panel = panel.child(tag);
    }
    panel
}

fn grid(origin: Position, w: &mut Window, c: &Colors) {
    stroke(w, 0.6, Strength::XXSoft.of(c.text), |p| {
        for i in -6..=6_i16 {
            for n in -60..=80_i16 {
                let at = origin + project((f32::from(n), f32::from(i) * 30.0));
                if n == -60 {
                    p.move_to(at);
                } else {
                    p.line_to(at);
                }
            }
        }
        for i in -2..=2_i16 {
            let lat = f32::from(i) * 30.0;
            p.move_to(origin + project((lat, -180.0)));
            p.line_to(origin + project((lat, 180.0)));
        }
    });
}

fn connect(leg: usize, origin: Position, window: &mut Window, colors: &Colors) {
    let start = origin + project(location(leg - 1));
    let end = origin + project(location(leg));
    let bend = match leg {
        1 => xy(34.0, -4.0),
        2 => xy(-34.0, -6.0),
        3 => xy(-30.0, -38.0),
        4 => xy(-9.0, 0.0),
        5 => xy(-18.0, -51.0),
        6 => xy(-58.0, 8.0),
        _ => xy(66.0, 42.0),
    };
    let curve = |t: f32| start + (end - start) * t + bend * (4.0 * t * (1.0 - t));
    let color = if leg == LAST { colors.current } else { Strength::XXStrong.of(colors.brand) };
    for (width, ink) in [(4.0, colors.pane), (if leg == LAST { 2.0 } else { 1.35 }, color)] {
        stroke(window, width, ink, |path| {
            path.move_to(start);
            for j in 1..=80_i16 {
                path.line_to(curve(f32::from(j) / 80.0));
            }
        });
    }
    let middle = curve(0.52);
    let delta = middle - curve(0.49);
    let angle = f32::from(delta.y).atan2(f32::from(delta.x));
    for offset in [-0.48, 0.48] {
        let (y, x) = (angle + offset).sin_cos();
        segment(window, middle, middle - xy(6.0 * x, 6.0 * y), 1.5, color);
    }
}

pub(super) fn regional(window: &Window, cx: &App) -> Div {
    let s = station(LAST);
    let (north, east) = s.coordinates();
    let c = look::colors(cx);
    let pin = iberia(location(LAST));
    let drawing = canvas(
        |_, _, _| {},
        move |b, (), w, cx| {
            draw_iberia(b, w, look::colors(cx), pin);
        },
    )
    .size_full();
    let coord = |text: String| {
        div()
            .typeset_code(window, cx)
            .text_color(c.current)
            .px(Space::Small)
            .corners(Corner::Control)
            .bg(c.pane)
            .child(text)
    };
    div()
        .relative()
        .size_full()
        .bg(c.sidebar)
        .overflow_hidden()
        .corners(Corner::Card)
        .child(drawing)
        .child(div().absolute().left(Space::Medium).top(pin.y - px(10.0)).child(coord(north)))
        .child(
            div()
                .absolute()
                .left(pin.x - px(47.0))
                .w(px(94.0))
                .flex()
                .justify_center()
                .bottom(Space::Medium)
                .child(coord(east)),
        )
        .child(label(pin + xy(20.0, 0.0), s.place, true, window, cx))
}

fn iberia((lat, lon): Location) -> Position {
    xy(339.0 + (lon + 1.8) * 27.2, 224.0 - (lat - 39.8) * 35.0)
}
fn draw_iberia(bounds: gpui_kit::Bounds<gpui_kit::Pixels>, window: &mut Window, colors: &Colors, pin: Position) {
    let origin = bounds.origin;
    let p = origin + pin;
    let top = bounds.top();
    let left = bounds.left();
    for i in -7..=7_i16 {
        let axes = origin + iberia((40.0 + f32::from(i) * 2.5, f32::from(i) * 2.5));
        segment(window, point(axes.x, top), point(axes.x, bounds.bottom()), 0.6, Strength::XXSoft.of(colors.text));
        segment(window, point(left, axes.y), point(bounds.right(), axes.y), 0.6, Strength::XXSoft.of(colors.text));
    }
    window.paint_layer(|window| {
        land((39.8, -1.8), (8.0, 14.0), |(lat, lon), country| {
            let pos = origin + iberia((lat, lon));
            let edge = (pos.x - left).min(bounds.right() - pos.x).min(pos.y - top).min(bounds.bottom() - pos.y);
            let light = (f32::from(edge) / 48.0).clamp(0.0, 1.0);
            let ink = if country == b"ES" {
                Strength::XXStrong.of_fading(colors.current, light)
            } else {
                Strength::Strong.of_fading(colors.text, light)
            };
            dot(window, pos, 2.1, ink);
        });
    });
    for (width, ink) in [(4.0, colors.sidebar), (0.8, Strength::XXStrong.of(colors.current))] {
        segment(window, point(left, p.y), point(bounds.right(), p.y), width, ink);
        segment(window, point(p.x, top), point(p.x, bounds.bottom()), width, ink);
    }
    marker(window, p, colors, true, 0.36);
}
