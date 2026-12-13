//! Two opposite views of the same earth. A station is on exactly one of them.
use std::f32::consts::PI;

use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, canvas, div, px};
use look::{Colors, Strength};

use super::drawing::{Position, disc, dot, label, marker, stroke, xy};
use super::visits::{LAST, Location, Sample, location, pins, station};
use crate::stations::land;

#[derive(Clone, Copy)]
struct Hemisphere {
    center: Position,
    radius: f32,
    north: f32,
    east: f32,
}

pub(super) fn pair(window: &Window, cx: &App, sample: Sample) -> Div {
    let many = sample != Sample::Short;
    let west = Hemisphere { center: xy(294.0, 275.0), radius: 235.0, north: 12.0, east: -36.0 };
    let east = Hemisphere { center: xy(826.0, 275.0), north: -west.north, east: west.east + 180.0, ..west };
    let globes = [west, east];
    let drawing = canvas(
        |_, _, _| {},
        move |bounds, (), window, cx| {
            let colors = look::colors(cx);
            for globe in globes {
                let center = bounds.origin + globe.center;
                globe.paint(center, window, colors);
                for place in pins(sample) {
                    let (offset, z) = globe.project((place.latitude, place.longitude));
                    if z > 0.0 {
                        let here = place.title() == station(LAST).title();
                        if many && !here {
                            disc(window, center + offset, 3.35, colors.pane);
                            disc(window, center + offset, 2.1, colors.text);
                        } else {
                            marker(window, center + offset, colors, here, 0.3);
                        }
                    }
                }
            }
        },
    )
    .size_full();
    let mut body = div().relative().w_full().h(px(542.0)).child(drawing);
    for (i, dx, dy) in [
        (0, 11.0, 0.0),
        (1, 11.0, 3.0),
        (2, 9.0, -8.0),
        (4, -60.0, -2.0),
        (5, -88.0, 0.0),
        (6, 11.0, 1.0),
        (LAST, if many { 21.0 } else { -100.0 }, 1.0),
    ] {
        if many && i != LAST {
            continue;
        }
        for globe in globes {
            let (p, z) = globe.project(location(i));
            if z > 0.0 {
                let where_to = globe.center + p + xy(dx, dy);
                body = body.child(label(where_to, station(i).place, i == LAST, window, cx));
            }
        }
    }
    body
}

impl Hemisphere {
    fn xyz(self, (lat, lon): Location) -> [f32; 3] {
        let (sin_lat, cos_lat) = lat.to_radians().sin_cos();
        let (sin_lon, cos_lon) = (lon - self.east).to_radians().sin_cos();
        let (up, forward) = self.north.to_radians().sin_cos();
        [cos_lat * sin_lon, cos_lat * cos_lon * up - sin_lat * forward, cos_lat * cos_lon * forward + sin_lat * up]
    }

    fn project(self, location: Location) -> (Position, f32) {
        let [x, y, z] = self.xyz(location);
        (xy(self.radius * x, self.radius * y), z)
    }

    fn paint(self, center: Position, window: &mut Window, colors: &Colors) {
        let r = self.radius;
        for i in (1..=24_i16).rev() {
            let t = f32::from(i) / 24.0;
            dot(window, center, r + 22.0 * t, Strength::XXSoft.of_fading(colors.brand, 0.14 * (1.0 - t).powi(3)));
        }
        dot(window, center, r + 0.8, Strength::XStrong.of(colors.brand));
        dot(window, center, r, colors.sidebar);
        for i in 0..20_i16 {
            self.rim(center, window, colors, f32::from(i) / 20.0);
        }
        self.grid(center, window, colors);
        self.terrain(center, window, colors);
    }

    fn rim(self, center: Position, window: &mut Window, colors: &Colors, t: f32) {
        let r = self.radius - 0.7 - t * t * 36.0;
        let ink = Strength::XSoft.of_fading(colors.brand, (1.0 - t) * 0.62);
        stroke(window, 0.8 + 3.6 * t, ink, |path| {
            for i in 0..=250_i16 {
                let angle = PI * (0.86 + f32::from(i) / 196.0);
                let p = center + xy(r * angle.cos(), r * angle.sin());
                if i == 0 {
                    path.move_to(p);
                } else {
                    path.line_to(p);
                }
            }
        });
    }

    fn grid(self, center: Position, window: &mut Window, colors: &Colors) {
        stroke(window, 0.65, Strength::XXSoft.of(colors.text), |lines| {
            let mut trace = |fixed: f32, meridian: bool, span: i16| {
                let mut last = false;
                for i in -span..=span {
                    let a = f32::from(i);
                    let (offset, z) = self.project(if meridian { (a, fixed) } else { (fixed, a) });
                    if z > 0.0 {
                        if last {
                            lines.line_to(center + offset);
                        } else {
                            lines.move_to(center + offset);
                        }
                    }
                    last = z > 0.0;
                }
            };
            for i in -12..12_i16 {
                let value = f32::from(i) * 15.0;
                trace(value, true, 90);
                if i.abs() < 6 {
                    trace(value, false, 180);
                }
            }
        });
    }

    fn terrain(self, center: Position, window: &mut Window, colors: &Colors) {
        let selected = station(LAST).code.as_bytes();
        let (lat_step, lon_step) = (4.0, 3.0);
        window.paint_layer(|window| {
            land((0.0, 0.0), (90.0, 180.0), |(lat, lon), country| {
                if (lat * 5.0 - 0.5).round() % lat_step != 0.0 || (lon * 3.5).round() % lon_step != 0.0 {
                    return;
                }
                let [x, y, z] = self.xyz((lat, lon));
                if z <= 0.015 {
                    return;
                }
                let polar = lat.to_radians().cos();
                let skip = if polar < 0.29 {
                    3.0
                } else if polar < 0.58 {
                    2.0
                } else {
                    1.0
                };
                if (lon * 3.5).round() % (lon_step * skip) != 0.0 {
                    return;
                }
                let p = center + xy(self.radius * x, self.radius * y);
                let bright = (z * 0.68 - 0.33 * y - 0.16 * x + 0.20).clamp(0.18, 0.97);
                let radius = 0.4 + z * 0.8;
                let warm = country == selected;
                let base = Strength::XXStrong.of_fading(colors.text_muted, bright);

                let ink = if warm { base.blend(Strength::XXStrong.of(colors.current)) } else { base };
                dot(window, p, radius, ink);
            });
        });
    }
}
