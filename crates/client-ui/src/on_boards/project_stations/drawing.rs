use gpui_kit::{
    App, Bounds, Div, Hsla, ParentElement as _, PathBuilder, Pixels, Point, Styled as _, Window, div, fill, point, px,
    size,
};
use look::{Colors, Corner, Shaped as _, Space, Strength, Type, Typeset as _};

pub(super) type Position = Point<Pixels>;
pub(super) fn xy(x: f32, y: f32) -> Position {
    point(px(x), px(y))
}

pub(super) fn dot(window: &mut Window, center: Position, r: f32, ink: Hsla) {
    let bounds = Bounds::new(center - xy(r, r), size(px(2.0 * r), px(2.0 * r)));
    window.paint_quad(fill(bounds, ink).corner_radii(px(r)));
}

pub(super) fn disc(window: &mut Window, center: Position, r: f32, ink: Hsla) {
    let mut path = PathBuilder::fill();
    path.move_to(center + xy(r, 0.0));
    for end in [xy(0.0, r), xy(-r, 0.0), xy(0.0, -r), xy(r, 0.0)] {
        path.arc_to(xy(r, r), px(0.0), false, true, center + end);
    }
    path.close();
    if let Ok(p) = path.build() {
        window.paint_path(p, ink);
    }
}

pub(super) fn stroke(window: &mut Window, width: f32, ink: Hsla, path: impl FnOnce(&mut PathBuilder)) {
    let mut shape = PathBuilder::stroke(px(width));
    path(&mut shape);
    if let Ok(p) = shape.build() {
        window.paint_path(p, ink);
    }
}

pub(super) fn segment(window: &mut Window, a: Position, b: Position, width: f32, ink: Hsla) {
    stroke(window, width, ink, |p| {
        p.move_to(a);
        p.line_to(b);
    });
}

pub(super) fn marker(window: &mut Window, p: Position, c: &Colors, active: bool, beat: f32) {
    arrival(window, p, c, if active { 1.0 } else { 0.0 }, beat);
}

pub(super) fn arrival(window: &mut Window, p: Position, c: &Colors, amount: f32, beat: f32) {
    if amount > 0.0 {
        let wave = |t: f32| 0.5 - 0.5 * (t * std::f32::consts::TAU).cos();
        disc(
            window,
            p,
            5.0 + (11.0 + 3.5 * wave(beat - 0.0625)) * amount,
            Strength::Strong.of_fading(c.brand, 1.0 - 0.35 * wave(beat)),
        );
        disc(
            window,
            p,
            5.0 + (5.0 + 1.5 * wave(beat)) * amount,
            Strength::XStrong.of_fading(c.current, 1.0 - 0.2 * wave(beat)),
        );
        disc(window, p, 5.0 + 1.5 * amount, c.pane);
        disc(window, p, 3.0 + 1.8 * amount, c.current);
        disc(window, p, 2.0 * amount, c.pane);
    } else {
        disc(window, p, 5.0, c.pane);
        disc(window, p, 3.0, c.text);
    }
}

pub(super) fn label(p: Position, name: &'static str, chosen: bool, window: &Window, cx: &App) -> Div {
    let c = look::colors(cx);
    div()
        .absolute()
        .left(p.x)
        .top(p.y - px(11.0))
        .px(Space::Small)
        .h(px(22.0))
        .flex()
        .items_center()
        .whitespace_nowrap()
        .bg(c.pane)
        .corners(Corner::Control)
        .typeset(Type::Detail, window)
        .emphasis()
        .text_color(if chosen { c.current } else { c.text_muted })
        .child(name)
}
