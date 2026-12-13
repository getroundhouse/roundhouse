//! The same route from orbit and from closer to the horizon.
use std::f32::consts::PI;

use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, canvas, div, px};
use look::{Colors, Strength};

use super::drawing::{Position, disc, dot, label, stroke, xy};
use super::visits::{FIRST_SANTS, LAST, Location, VISITS, Visit, location, station};
use crate::stations::land;

#[derive(Clone, Copy)]
pub(super) struct Globe {
    visit: Visit,
    tall: bool,
    center: Position,
    radius: f32,
    north: f32,
    east: f32,
    tilt: f32,
}

impl Globe {
    pub(super) fn new(visit: Visit, tall: bool) -> Self {
        let interpolation = |a: f32, b: f32| a + (b - a) * visit.progress;
        let angles = |index: usize| {
            if tall {
                match index {
                    5 => (-5.0, -54.0),
                    6 => (-45.0, -42.0),
                    _ => (-19.0, 6.0),
                }
            } else {
                match index {
                    0 => (32.0, 124.0),
                    1 => (-20.0, 130.0),
                    2 => (16.0, 87.0),
                    3 => (36.0, 24.0),
                    4 => (46.0, -9.0),
                    5 => (33.0, -54.0),
                    6 => (-16.0, -51.0),
                    _ => (22.0, -24.0),
                }
            }
        };
        let (a, b) = angles(visit.from);
        let (d, e) = angles(visit.to);
        let (center, radius, tilt) =
            if tall { (xy(800.0, 486.0), 444.0, 0.64) } else { (xy(341.0, 321.0), 290.0, 0.0) };
        Self { visit, tall, center, radius, north: interpolation(a, d), east: interpolation(b, e), tilt }
    }

    fn xyz(self, (north, east): Location) -> [f32; 3] {
        let (sin_lat, cos_lat) = north.to_radians().sin_cos();
        let (sin_lon, cos_lon) = (east - self.east).to_radians().sin_cos();
        let (up, forward) = self.north.to_radians().sin_cos();
        let (sin_tilt, cos_tilt) = self.tilt.sin_cos();
        let y = cos_lat * cos_lon * up - sin_lat * forward;
        [
            cos_tilt * cos_lat * sin_lon - sin_tilt * y,
            cos_tilt * y + sin_tilt * cos_lat * sin_lon,
            cos_lat * cos_lon * forward + sin_lat * up,
        ]
    }

    fn project(self, location: Location) -> (Position, f32) {
        let [x, y, z] = self.xyz(location);
        (xy(self.radius * x, self.radius * y), z)
    }

    pub(super) fn picture(self, window: &Window, cx: &App) -> Div {
        let drawing = canvas(
            |_, _, _| {},
            move |bounds, (), window, cx| {
                self.paint(bounds.origin + self.center, window, look::colors(cx));
            },
        )
        .size_full();
        let mut view = div().relative().size_full().overflow_hidden().child(drawing);
        for (i, _) in VISITS.iter().enumerate() {
            if i == FIRST_SANTS && self.visit.at() != i || i == LAST && self.visit.at() == FIRST_SANTS {
                continue;
            }
            let chosen = i == self.visit.at();
            let (pt, z) = self.project(location(i));
            let p = pt + self.center;
            if z < 0.2 || (!chosen && (self.tall && i != LAST - 1 || !matches!(i, 4..=6))) {
                continue;
            }
            if self.tall && (p.x < px(390.0) || p.y > px(498.0)) {
                continue;
            }
            let delta = if self.tall && i == 6 {
                xy(15.0, 9.0)
            } else if chosen {
                if self.tall { xy(-38.0, 30.0) } else { xy(21.0, 0.0) }
            } else {
                match i {
                    4 => xy(9.0, -9.0),
                    5 => xy(-88.0, -1.0),
                    6 => xy(11.0, 4.0),
                    _ => xy(10.0, 0.0),
                }
            };
            view = view.child(label(p + delta, station(i).place, chosen, window, cx).opacity(
                if i == self.visit.from || i == self.visit.to {
                    ((self.visit.progress - 0.5).abs() * 3.0).min(1.0)
                } else {
                    1.0
                },
            ));
        }
        view
    }

    fn paint(self, center: Position, window: &mut Window, colors: &Colors) {
        let r = self.radius;
        // A fine rim over successively fainter rings against the dark pane.
        for i in (1..=28_i16).rev() {
            let t = f32::from(i) / 28.0;
            dot(window, center, r + 22.0 * t, Strength::XXSoft.of_fading(colors.brand, 0.15 * (1.0 - t).powi(3)));
        }
        dot(window, center, r + 0.8, Strength::XStrong.of(colors.brand));
        dot(window, center, r, colors.sidebar);
        for i in 0..20_i16 {
            let t = f32::from(i) / 20.0;
            self.rim(center, window, colors, t);
        }
        self.grid(center, window, colors);
        self.terrain(center, window, colors);
        for leg in 1..=LAST {
            if !self.tall || leg == self.visit.to {
                self.arc(leg, center, window, colors);
            }
        }
        for (i, _) in VISITS.iter().enumerate() {
            if i == FIRST_SANTS && self.visit.to != i || i == LAST && self.visit.to == FIRST_SANTS {
                continue;
            }
            let (at, z) = self.project(location(i));
            if z > 0.02 && (!self.tall || i == self.visit.to || i + 1 == self.visit.to) {
                let t = self.visit.progress;
                let strength = if i == self.visit.to {
                    ((t - 0.87) / 0.13).clamp(0.0, 1.0)
                } else if i == self.visit.from {
                    (1.0 - t * 7.0).max(0.0)
                } else {
                    0.0
                };
                super::drawing::arrival(window, center + at, colors, strength, self.visit.beat);
            }
        }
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
        let selected = station(self.visit.at()).code.as_bytes();
        let (lat_step, lon_step) = if self.tall { (2.0, 2.0) } else { (4.0, 3.0) };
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
                let radius = (0.34 + z * 0.96) * if self.tall { 1.07 } else { 1.0 };
                let warm = country == selected;
                let base = Strength::XXStrong.of_fading(colors.text_muted, bright);
                let light = ((self.visit.progress - 0.5).abs() * 3.0).min(1.0);
                let ink = if warm { base.blend(Strength::XXStrong.of_fading(colors.current, light)) } else { base };
                dot(window, p, radius, ink);
            });
        });
    }

    /// Interpolate two unit vectors along their shorter arc and raise it a little off the earth.
    fn arc(self, leg: usize, center: Position, window: &mut Window, colors: &Colors) {
        let start = self.xyz(location(leg - 1));
        let end = self.xyz(location(leg));
        let active = leg == self.visit.to;
        let angle = (start[0] * end[0] + start[1] * end[1] + start[2] * end[2]).clamp(-1.0, 1.0).acos();
        let at = |t: f32| {
            let sine = angle.sin().max(0.0001);
            let coord = |n: usize| (start[n] * ((1.0 - t) * angle).sin() + end[n] * (angle * t).sin()) / sine;
            let lift = 1.0 + (PI * t).sin() * if self.tall { 0.074 } else { 0.055 } * angle;
            let radius = self.radius * lift;
            let z = coord(2);
            let visible = z > 0.0 || (1.0 - z * z) * lift * lift > 1.0;
            (center + xy(radius * coord(0), radius * coord(1)), visible)
        };
        let line = |window: &mut Window, width, ink, end: f32| {
            stroke(window, width, ink, |path| {
                let mut drawing = false;
                for i in 0..=120_i16 {
                    let (p, visible) = at(f32::from(i) / 120.0 * end);
                    if visible {
                        if drawing {
                            path.line_to(p);
                        } else {
                            path.move_to(p);
                        }
                    }
                    drawing = visible;
                }
            });
        };
        line(window, 4.0, Strength::XXStrong.of(colors.pane), 1.0);
        let base = if leg <= self.visit.to {
            Strength::XXStrong.of(colors.brand)
        } else {
            Strength::Strong.of(colors.text_muted)
        };
        line(window, 1.4, base, 1.0);
        let (mid, visible) = at(0.5);
        let diff = mid - at(0.47).0;
        if visible && !active && angle > 0.52 {
            let theta = f32::from(diff.y).atan2(f32::from(diff.x));
            for offset in [-0.48, 0.48] {
                let (s, v) = (theta + offset).sin_cos();
                super::drawing::segment(window, mid, mid - xy(v * 6.0, s * 6.0), 1.5, colors.brand);
            }
        }
        if active {
            let t = self.visit.progress;
            line(window, 5.0, Strength::Soft.of(colors.brand), t);
            line(window, 1.9, colors.current, t);
            let (p, shown) = at(t);
            if t < 0.99 && shown {
                disc(window, p, 10.0, Strength::Medium.of(colors.brand));
                disc(window, p, 6.0, Strength::XStrong.of(colors.brand));
                disc(window, p, 3.0, colors.main);
            }
        }
    }
}
