//! One grid for the world, sampled by tools/stations/map.py from Natural Earth at 1:50m.

use gpui_kit::{
    App, Bounds, Context, Div, ElementId, Hsla, IntoElement, ParentElement as _, PathBuilder, Pixels, Point, Render,
    StyleRefinement, Styled as _, Window, canvas, div, fill, point, px, relative, size,
};
use look::{Colors, Corner, Shaped as _, Space, Strength, Type, Typeset as _};

use super::Station;
use super::view::Rings;

type Position = Point<Pixels>;

#[derive(Clone, Copy)]
pub(super) struct Map {
    station: Station,
    center: (f32, f32),
    scale: f32,
    longitude_factor: f32,
    pulse: f32,
}

impl Map {
    pub(super) fn new(station: Station, zoom: f32, pulse: f32) -> Self {
        // Frame the Iberian Peninsula as a whole. Elsewhere leave room east of the pin for the label.
        let (north, east) =
            if station.code == "ES" { (44.5, 1.0) } else { (station.latitude + 3.0, station.longitude + 1.0) };
        let center = (north - 4.0 * zoom, east - 2.7 * zoom);
        // A degree of longitude covers less ground as the view moves away from the equator.
        let longitude_factor = center.0.to_radians().cos();
        Self { station, center, scale: 10.5 + 7.0 * zoom, longitude_factor, pulse }
    }

    fn offset(self, (lat, lon): (f32, f32)) -> Position {
        let (north, east) = self.center;
        let x = (lon - east) * self.longitude_factor;
        point(px(x * self.scale), px((north - lat) * self.scale))
    }

    fn pin(self) -> Position {
        // A thousandth of a degree is less than a fiftieth of a point at the closest scale.
        let coordinate = |degrees: f32| (degrees * 1000.0).round() / 1000.0;
        self.offset((coordinate(self.station.latitude), coordinate(self.station.longitude)))
    }

    pub(super) fn picture(self, rings: Rings, window: &mut Window, cx: &mut App) -> Div {
        // Once the country lights up, reuse the dots and crosshairs behind the moving rings.
        let background = if self.pulse < 1.0 {
            self.drawing().into_any_element()
        } else {
            let key = (ElementId::from("station-map"), self.station.title);
            let map = window.use_keyed_state(key, cx, |_, _| self);
            map.cached(StyleRefinement::default().size_full()).into_any_element()
        };
        let pin = self.pin();
        let marker = canvas(
            |_, _, _| {},
            move |bounds, (), window, cx| {
                rings.draw(bounds.center() + pin, window, look::colors(cx));
            },
        );
        div()
            .relative()
            .flex_none()
            .h(px(204.0))
            .overflow_hidden()
            .corners(Corner::Control)
            .bg(look::colors(cx).pane)
            .child(background)
            .children(self.labels(pin, window, cx))
            // The outer ring reaches into the city's padding at its widest.
            .child(marker.absolute().top_0().left_0().size_full())
    }

    fn labels(self, pin: Position, window: &Window, cx: &App) -> [Div; 3] {
        let colors = look::colors(cx);
        let (latitude, longitude) = self.station.coordinates();
        let number = |text: String| {
            div()
                .flex_none()
                .whitespace_nowrap()
                .typeset_code(window, cx)
                .px(Space::XSmall)
                .corners(Corner::InlineControl)
                .text_color(Strength::XXStrong.of(colors.current))
                .bg(colors.pane)
                .child(text)
        };
        // The pin is an offset from the center. Shift each centered label by the same offset
        // along its edge so the text stays on the line at any width and throughout the zoom.
        let latitude = div()
            .absolute()
            .flex()
            .h_full()
            .items_center()
            .top(pin.y)
            .left(Space::Small)
            .opacity(self.pulse)
            .child(number(latitude));
        let longitude = div()
            .absolute()
            .flex()
            .w_full()
            .justify_center()
            .left(pin.x)
            .bottom(Space::Small)
            .opacity(self.pulse)
            .child(number(longitude));
        let city = div()
            .absolute()
            .left(relative(0.5))
            .top(relative(0.5))
            .ml(pin.x + Space::Large.size())
            .mt(pin.y - px(10.0))
            .px(Space::Small)
            .corners(Corner::InlineControl)
            .bg(colors.pane)
            .typeset(Type::Detail, window)
            .emphasis()
            .text_color(colors.current)
            .child(self.station.place);
        [latitude, longitude, city]
    }

    fn drawing(self) -> impl IntoElement {
        canvas(|_, _, _| {}, move |bounds, (), window, cx| self.draw(bounds, window, look::colors(cx))).size_full()
    }

    fn draw(self, bounds: Bounds<Pixels>, window: &mut Window, colors: &Colors) {
        let at = |location| bounds.center() + self.offset(location);
        let here = bounds.center() + self.pin();
        window.paint_layer(|window| {
            let (north, east) = self.center;
            // Fade nearby grid lines as the crosshairs come into view.
            let grid = |distance: Pixels| {
                let near = (1.0 - distance.abs() / Space::Medium.size()).clamp(0.0, 1.0);
                Strength::XXSoft.of_fading(colors.text, 1.0 - near * self.pulse)
            };
            let line = px(0.5);
            for i in -8..=8_i16 {
                let step = f32::from(i);
                let x = at((north, ((east / 5.0).round() + step) * 5.0)).x;
                let y = at((((north / 5.0).round() + step) * 5.0, east)).y;
                let vertical = Bounds::new(point(x, bounds.top()), size(line, bounds.size.height));
                let horizontal = Bounds::new(point(bounds.left(), y), size(bounds.size.width, line));
                window.paint_quad(fill(vertical, grid(x - here.x)));
                window.paint_quad(fill(horizontal, grid(y - here.y)));
            }
        });
        window.paint_layer(|window| {
            let height = f32::from(bounds.size.height) / (2.0 * self.scale);
            let width = f32::from(bounds.size.width) / (2.0 * self.scale * self.longitude_factor);
            land(self.center, (height, width), |location, country| {
                let p = at(location);
                if !bounds.contains(&p) {
                    return;
                }
                let edge = (p.x - bounds.left()).min(bounds.right() - p.x);
                let light = (edge / px(64.0)).min(1.0);
                let radius = self.scale * 0.064;
                dot(window, p, radius, Strength::Medium.of_fading(colors.text, light));
                if country == self.station.code.as_bytes() {
                    let delta = p - here;
                    let distance = f32::from(delta.x).hypot(f32::from(delta.y));
                    let across = (self.pulse * 216.0 - distance) / 28.0;
                    let glow = 0.5 + 0.5 * (1.0 - (across - 1.0).abs()).max(0.0);
                    let ink = Strength::XXStrong.of_fading(colors.current, across.clamp(0.0, 1.0) * glow);
                    dot(window, p, radius, ink);
                }
            });
        });
        self.crosshairs(bounds, here, window, colors);
    }

    fn crosshairs(self, bounds: Bounds<Pixels>, here: Position, window: &mut Window, colors: &Colors) {
        // Dim a narrow strip of the dots so the lines read as clearly over land as over water.
        for (width, ink) in [
            (3.0, Strength::XXStrong.of_fading(colors.pane, self.pulse)),
            (0.75, Strength::XStrong.of_fading(colors.current, self.pulse)),
        ] {
            let mut axes = PathBuilder::stroke(px(width));
            axes.move_to(point(here.x, bounds.top()));
            axes.line_to(point(here.x, bounds.bottom()));
            axes.move_to(point(bounds.left(), here.y));
            axes.line_to(point(bounds.right(), here.y));
            if let Ok(lines) = axes.build() {
                window.paint_path(lines, ink);
            }
        }
    }
}

impl Render for Map {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.drawing()
    }
}

impl Rings {
    fn draw(self, here: Position, window: &mut Window, colors: &Colors) {
        let outer = Strength::Medium.of_fading(colors.brand, 1.0 - 0.35 * self.outer);
        let inner = Strength::Strong.of_fading(colors.current, 1.0 - 0.2 * self.inner);
        circle(window, here, 16.0 + 3.5 * self.outer, outer);
        circle(window, here, 10.0 + 1.5 * self.inner, inner);
        circle(window, here, 6.5, colors.pane);
        circle(window, here, 4.8, colors.current);
        circle(window, here, 2.0, colors.pane);
    }
}

// A quad snaps each edge to a device pixel. Keep the pin's curves at fractional positions
// so its rings can expand by less than a pixel without shifting their center.
fn circle(window: &mut Window, center: Position, radius: f32, color: Hsla) {
    let r = px(radius);
    let right = point(r, px(0.0));
    let down = point(px(0.0), r);
    let mut path = PathBuilder::fill();
    path.move_to(center + right);
    for end in [center + down, center - right, center - down, center + right] {
        path.arc_to(point(r, r), px(0.0), false, true, end);
    }
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

fn dot(window: &mut Window, center: Position, radius: f32, color: Hsla) {
    let r = px(radius);
    let bounds = Bounds::new(center - point(r, r), size(r * 2.0, r * 2.0));
    window.paint_quad(fill(bounds, color).corner_radii(r));
}

// One eight-byte record per horizontal run of land. Find the first visible row, then only visit
// dots inside the longitude range. Latitudes are spaced 1/5° apart and longitudes 2/7° apart.
pub(crate) fn land(center: (f32, f32), reach: (f32, f32), mut draw: impl FnMut((f32, f32), &[u8])) {
    let (north, east) = center;
    let (height, width) = reach;
    let (runs, _) = include_bytes!("world.bin").as_chunks::<8>();
    let latitude = |run: &[u8; 8]| (f32::from(i16::from_le_bytes([run[0], run[1]])) + 0.5) / 5.0;
    let start = runs.partition_point(|run| latitude(run) < north - height);
    for run in &runs[start..] {
        let lat = latitude(run);
        if lat > north + height {
            break;
        }
        let first = i16::from_le_bytes([run[2], run[3]]);
        let end = i16::from_le_bytes([run[4], run[5]]);
        if f32::from(first) > (east + width) * 3.5 || f32::from(end) < (east - width) * 3.5 {
            continue;
        }
        for column in first..end {
            let lon = f32::from(column) / 3.5;
            if (lon - east).abs() <= width {
                draw((lat, lon), &run[6..]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_map_leaves_lake_michigan_open_between_its_shores() {
        let has_land = |longitude| {
            let mut found = false;
            land((43.1, longitude), (0.2, 0.2), |_, _| found = true);
            found
        };
        assert!(has_land(-88.5));
        assert!(!has_land(-87.0));
        assert!(has_land(-85.5));
    }
}
