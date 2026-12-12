//! Natural Earth's 1:50m land and country outlines, sampled at cell centres for the station card.
//! In europe.txt, S is Spain, # is other land and a dot is water.

use gpui_kit::{
    App, Bounds, Div, Hsla, ParentElement as _, Pixels, Point, Styled as _, Window, canvas, div, fill, point, px,
    relative, size,
};
use look::{Colors, Corner, Shaped as _, Space, Strength, Type, Typeset as _};

type Position = Point<Pixels>;
const SANTS: (f32, f32) = (41.379, 2.14);

#[derive(Clone, Copy)]
pub(super) struct Map {
    zoom: f32,
    pulse: f32,
}

impl Map {
    pub(super) fn new(zoom: f32, pulse: f32) -> Self {
        Self { zoom, pulse }
    }

    fn scale(self) -> f32 {
        10.5 + 7.0 * self.zoom
    }

    // Centre the wide view on western Europe and the closer view on the Iberian Peninsula.
    fn offset(self, (lat, lon): (f32, f32)) -> Position {
        let north = 44.5 - 4.0 * self.zoom;
        let east = 1.0 - 2.7 * self.zoom;
        let x = (lon - east) * north.to_radians().cos();
        point(px(x * self.scale()), px((north - lat) * self.scale()))
    }

    pub(super) fn picture(self, window: &Window, cx: &App) -> Div {
        let colors = look::colors(cx);
        let drawing = canvas(|_, _, _| {}, move |bounds, (), window, cx| self.draw(bounds, window, look::colors(cx)));
        let pin = self.offset(SANTS);
        let label = div()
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
            .child("Barcelona");
        div()
            .relative()
            .flex_none()
            .h(px(204.0))
            .overflow_hidden()
            .corners(Corner::Control)
            .bg(colors.pane)
            .child(drawing.size_full())
            .child(label)
    }

    fn draw(self, bounds: Bounds<Pixels>, window: &mut Window, colors: &Colors) {
        let at = |location| bounds.center() + self.offset(location);
        window.paint_layer(|window| {
            for i in -4..=5_i16 {
                let lon = f32::from(i) * 5.0;
                let x = at((45.0, lon)).x;
                let y = at((45.0 + lon, 0.0)).y;
                let ink = Strength::XXSoft.of(colors.text);
                let line = px(0.5);
                window.paint_quad(fill(Bounds::new(point(x, bounds.top()), size(line, bounds.size.height)), ink));
                window.paint_quad(fill(Bounds::new(point(bounds.left(), y), size(bounds.size.width, line)), ink));
            }
        });
        let here = at(SANTS);
        window.paint_layer(|window| {
            land(|location, spain| {
                let p = at(location);
                if !bounds.contains(&p) {
                    return;
                }
                let edge = (p.x - bounds.left()).min(bounds.right() - p.x);
                let light = (edge / px(64.0)).min(1.0);
                let radius = self.scale() * 0.064;
                dot(window, p, radius, Strength::Medium.of_fading(colors.text, light));
                if spain {
                    let delta = p - here;
                    let distance = f32::from(delta.x).hypot(f32::from(delta.y));
                    let across = (self.pulse * 216.0 - distance) / 28.0;
                    let glow = 0.5 + 0.5 * (1.0 - (across - 1.0).abs()).max(0.0);
                    let ink = Strength::XXStrong.of_fading(colors.current, across.clamp(0.0, 1.0) * glow);
                    dot(window, p, radius, ink);
                }
            });
        });
        dot(window, here, 16.0, Strength::Medium.of(colors.brand));
        dot(window, here, 10.0, Strength::Strong.of(colors.current));
        dot(window, here, 6.5, colors.pane);
        dot(window, here, 4.8, colors.current);
        dot(window, here, 2.0, colors.pane);
    }
}

fn dot(window: &mut Window, center: Position, radius: f32, color: Hsla) {
    let r = px(radius);
    let bounds = Bounds::new(center - point(r, r), size(r * 2.0, r * 2.0));
    window.paint_quad(fill(bounds, color).corner_radii(r));
}

// The grid covers 58°N to 32°N, 23°W to 25°E.
#[expect(clippy::cast_precision_loss, reason = "the map is 168 by 130 samples")]
fn land(mut draw: impl FnMut((f32, f32), bool)) {
    for (i, row) in include_str!("europe.txt").lines().enumerate() {
        let latitude = 58.0 - 0.2 * (i as f32 + 0.5);
        for (j, cell) in row.bytes().enumerate() {
            if cell != b'.' {
                draw((latitude, -23.0 + 48.0 * (j as f32 + 0.5) / row.len() as f32), cell == b'S');
            }
        }
    }
}
