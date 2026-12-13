//! All the connections visible at once.
use gpui_kit::{App, Div, Hsla, ParentElement as _, Styled as _, Window, canvas, div, px};
use look::{Colors, Corner, Shaped as _, Strength};

use super::drawing::{Position, disc, dot, label, marker, stroke, xy};
use super::visits::{LAST, Location, Sample, location, pins, station};
use crate::stations::land;

fn project((lat, lon): Location) -> Position {
    let across = lon * 2.98 * (1.0 - 0.31 * (lat / 90.0).powi(2));
    xy(560.0 + across, 290.0 - lat * 3.15)
}

pub(super) fn world(window: &Window, cx: &App, sample: Sample, focus: bool) -> Div {
    let many = sample != Sample::Short;
    let drawing = canvas(
        |_, _, _| {},
        move |bounds, (), w, cx| {
            let origin = bounds.origin;
            let c = look::colors(cx);
            grid(origin, w, c);
            terrain(origin, w, c);
            if focus {
                arrivals(w, origin, c, sample);
                return;
            }
            if many {
                route(w, origin, &sample.visits(), 1.0, 1.05, Strength::Strong.of(c.current));
            } else {
                route(w, origin, &Sample::Short.visits(), 1.0, 3.6, c.pane);
                route(w, origin, &Sample::Short.visits(), 1.0, 1.4, Strength::XXStrong.of(c.current));
            }
            for s in pins(sample) {
                let pos = origin + project((s.latitude, s.longitude));
                let here = s.title() == station(LAST).title();
                if many && !here {
                    disc(w, pos, 3.4, c.pane);
                    disc(w, pos, 2.1, c.text);
                } else {
                    marker(w, pos, c, here, 0.3);
                }
            }
        },
    )
    .size_full();
    let mut panel = div().relative().w_full().h(px(512.0)).overflow_hidden().child(drawing);
    if focus {
        return arrival_labels(panel, sample, window, cx);
    }
    for (i, dx, dy) in [
        (0, 11.0, -10.0),
        (1, 10.0, 12.0),
        (2, -76.0, 12.0),
        (4, 10.0, -7.0),
        (5, -87.0, 0.0),
        (6, -112.0, 5.0),
        (LAST, -106.0, 0.0),
    ] {
        if many && i != LAST {
            continue;
        }
        panel = panel.child(label(project(location(i)) + xy(dx, dy), station(i).place, i == LAST, window, cx));
    }
    panel
}

fn terrain(origin: Position, w: &mut Window, c: &Colors) {
    let selected = station(LAST).code.as_bytes();
    w.paint_layer(|w| {
        land((0.0, 0.0), (90.0, 180.0), |(lat, lon), country| {
            if (lat * 5.0 - 0.5).round() % 6.0 != 0.0 || (lon * 3.5).round() % 4.0 != 0.0 {
                return;
            }
            let p = project((lat, lon));
            let fade = (f32::from((p.y - px(24.0)).min(px(491.0) - p.y)) / 42.0).clamp(0.0, 1.0);
            let ink =
                if country == selected { c.current } else { Strength::XStrong.of_fading(c.text_muted, fade * 0.9) };
            dot(w, p + origin, 1.15, ink);
        });
    });
}

pub(super) fn small(cx: &App) -> Div {
    let drawing = canvas(
        |_, _, _| {},
        move |b, (), w, cx| {
            let c = look::colors(cx);
            let origin = b.origin + xy(0.0, 2.0);
            let at = |place| origin + project(place) * (142.0 / 1120.0);
            let all: Vec<_> = pins(Sample::Short).collect();
            w.paint_layer(|w| {
                land((0.0, 0.0), (90.0, 180.0), |(lat, lon), country| {
                    if (lat * 5.0 - 0.5).round() % 22.0 != 0.0 || (lon * 3.5).round() % 15.0 != 0.0 {
                        return;
                    }
                    if lat < -60.0 {
                        return;
                    }
                    let active = all.iter().any(|s| s.code.as_bytes() == country);
                    let ink = if active { Strength::XXStrong.of(c.current) } else { Strength::Strong.of(c.text) };
                    dot(w, at((lat, lon)), 0.6, ink);
                });
            });
            route(w, origin, &Sample::Short.visits(), 142.0 / 1120.0, 0.85, c.brand);
            for s in all {
                let p = at((s.latitude, s.longitude));
                disc(w, p, 2.2, c.pane);
                disc(w, p, 1.35, c.text);
            }
            let p = at(location(LAST));
            disc(w, p, 4.0, Strength::Strong.of(c.brand));
            disc(w, p, 2.7, c.pane);
            disc(w, p, 1.8, c.current);
        },
    )
    .size_full();
    div()
        .flex_none()
        .w(px(142.0))
        .h(px(72.0))
        .bg(look::colors(cx).pane)
        .corners(Corner::Control)
        .overflow_hidden()
        .child(drawing)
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

fn vector(s: crate::Station) -> [f32; 3] {
    let (up, radius) = s.latitude.to_radians().sin_cos();
    let (east, front) = s.longitude.to_radians().sin_cos();
    [radius * front, radius * east, up]
}

// Project points along the chord back onto the sphere to trace each great circle.
fn route(window: &mut Window, origin: Position, visits: &[crate::Station], scale: f32, width: f32, ink: Hsla) {
    let route: Vec<_> = visits.iter().copied().map(vector).collect();
    stroke(window, width, ink, |path| {
        for [start, end] in route.array_windows() {
            let mut previous = 0.0;
            let steps =
                if start[0] * end[0] + start[1] * end[1] + start[2] * end[2] < -0.95 { 1500_i16 } else { 160_i16 };
            for step in 0..=steps {
                let t = f32::from(step) / f32::from(steps);
                let part = |axis: usize| start[axis] * (1.0 - t) + end[axis] * t;
                let (x, y) = (part(0), part(1));
                let lat = part(2).atan2(x.hypot(y)).to_degrees();
                let lon = y.atan2(x).to_degrees();
                let p = origin + project((lat, lon)) * scale;
                if step == 0 || (lon - previous).abs() > 180.0 {
                    path.move_to(p);
                } else {
                    path.line_to(p);
                }
                previous = lon;
            }
        }
    });
}

fn starts(sample: Sample) -> Vec<crate::Station> {
    sample.visits().array_windows().filter_map(|[a, b]| (b.title() == station(LAST).title()).then_some(*a)).collect()
}

fn arrivals(window: &mut Window, origin: Position, c: &Colors, sample: Sample) {
    let here = station(LAST);
    let pos = |s: crate::Station| origin + project((s.latitude, s.longitude));
    route(window, origin, &sample.visits(), 1.0, 0.95, Strength::XSoft.of(c.current));
    for s in pins(sample) {
        disc(window, pos(s), 3.1, c.pane);
        disc(window, pos(s), 1.92, Strength::XXStrong.of(c.text));
    }
    let sources = starts(sample);
    for s in &sources {
        route(window, origin, &[*s, here], 1.0, 3.6, c.pane);
        route(window, origin, &[*s, here], 1.0, 1.55, c.current);
    }
    for s in sources {
        marker(window, pos(s), c, false, 0.0);
    }
    marker(window, pos(here), c, true, 0.3);
}

fn arrival_labels(mut panel: Div, sample: Sample, window: &Window, cx: &App) -> Div {
    let sources = starts(sample);
    let here = station(LAST);
    let count = sample.visits().iter().filter(|s| s.title() == here.title()).count();
    for s in sources {
        let offset = if s.longitude < -40.0 {
            xy(-100.0, 5.0)
        } else if s.longitude < 1.0 {
            xy(-72.0, -7.0)
        } else if s.latitude > 48.0 && s.longitude < 12.0 {
            xy(-39.0, -28.0)
        } else if s.latitude < 26.0 {
            xy(-77.0, 4.0)
        } else {
            xy(11.0, 0.0)
        };
        panel = panel.child(label(project((s.latitude, s.longitude)) + offset, s.place, false, window, cx));
    }
    panel.child(label(
        project(location(LAST)) + xy(-188.0, if here.latitude > 48.0 { 28.0 } else { 12.0 }),
        format!("{}   ·   {count} visits", here.title()),
        true,
        window,
        cx,
    ))
}
