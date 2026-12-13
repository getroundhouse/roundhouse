use gpui_kit::{
    App, BorderStyle, Bounds, Corners, Edges, Hsla, IntoElement, PathBuilder, Pixels, Point, RenderOnce, Styled as _,
    Window, canvas, fill, point, px, quad, transparent_black,
};

use crate::fan::{disc, in_one_layer};
use crate::small_fan::SmallFan;
use crate::{IconSize, colors};

// In units of the 16 by 16 grid shared by the icons.
const STROKE: f32 = 1.3;

#[derive(IntoElement)]
pub enum BuiltInIcon {
    BrowserWindow,
    Display,
    TwoToneFan,
}

impl RenderOnce for BuiltInIcon {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = colors(cx);
        let (ink, copper) = (colors.text_muted, colors.brand);
        canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let unit = bounds.size.width / 16.0;
                let stroke = unit * STROKE;
                let at = |x, y| bounds.origin + point(unit * x, unit * y);
                match self {
                    Self::TwoToneFan => two_tone(window, bounds, copper, ink),
                    Self::BrowserWindow => {
                        window.paint_quad(quad(
                            Bounds::from_corners(at(0.5, 1.5), at(15.5, 14.5)),
                            Corners::all(unit * 2.5),
                            transparent_black(),
                            Edges::all(stroke),
                            ink,
                            BorderStyle::default(),
                        ));
                        window.paint_quad(fill(Bounds::from_corners(at(1.5, 6.5), at(14.5, 7.5)), ink));
                        disc(window, at(4.0, 4.5), unit, copper);
                        window.paint_quad(
                            fill(Bounds::from_corners(at(6.5, 3.75), at(12.5, 5.25)), copper).corner_radii(unit),
                        );
                    }
                    Self::Display => display(window, at, unit, ink, copper),
                }
            },
        )
        .size(IconSize::Large.size(window))
        .flex_none()
    }
}

fn two_tone(window: &mut Window, bounds: Bounds<Pixels>, copper: Hsla, outer: Hsla) {
    let fan = SmallFan::within(bounds, window.scale_factor());
    in_one_layer(window, |window| {
        for dot in fan.dots() {
            let color = if dot.row + 1 == fan.rows() { outer } else { copper };
            disc(window, dot.at, fan.dot(), color);
        }
        fan.turntable().paint(window, fan.center(), copper);
    });
}

fn display(window: &mut Window, at: impl Fn(f32, f32) -> Point<Pixels>, unit: Pixels, ink: Hsla, copper: Hsla) {
    // Leave a break in the bezel so the pointer stays clear against any background.
    let radius = point(unit * 2.0, unit * 2.0);
    let mut frame = PathBuilder::stroke(unit * STROKE);
    frame.move_to(at(14.75, 7.5));
    frame.line_to(at(14.75, 3.5));
    frame.arc_to(radius, px(0.0), false, false, at(12.75, 1.5));
    frame.line_to(at(3.25, 1.5));
    frame.arc_to(radius, px(0.0), false, false, at(1.25, 3.5));
    frame.line_to(at(1.25, 9.5));
    frame.arc_to(radius, px(0.0), false, false, at(3.25, 11.5));
    frame.line_to(at(8.25, 11.5));
    frame.move_to(at(6.5, 11.5));
    frame.line_to(at(6.5, 14.5));
    frame.move_to(at(4.0, 14.5));
    frame.line_to(at(9.0, 14.5));
    if let Ok(path) = frame.build() {
        window.paint_path(path, ink);
    }
    polygon(
        window,
        copper,
        at(8.25, 6.5),
        &[at(15.75, 10.0), at(13.0, 10.75), at(15.5, 13.75), at(14.0, 15.0), at(11.5, 12.0), at(10.5, 14.5)],
    );
}

fn polygon(window: &mut Window, color: Hsla, start: Point<Pixels>, rest: &[Point<Pixels>]) {
    let mut path = PathBuilder::fill();
    path.move_to(start);
    for &vertex in rest {
        path.line_to(vertex);
    }
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}
