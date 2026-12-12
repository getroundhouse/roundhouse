use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::h_flex;
use gpui_kit::{
    App, Bounds, HitboxBehavior, Hsla, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent,
    ParentElement as _, Pixels, Styled as _, TestSupportExt as _, Window, canvas, div, fill, point, px, size,
};
use look::{Colors, Hand as _, Space};

use super::history::{COLUMNS, Plot, ms};

// Four intervals high. The separate track underneath marks input even for the first draw after a pause.
const UNIT: Pixels = px(14.0);
const SCROLL: Pixels = px(18.0);

pub(super) fn ink(time: Duration, budget: Duration, colors: &Colors, normal: Hsla) -> Hsla {
    let height = time.div_duration_f32(budget);
    if height < 1.5 {
        normal
    } else if height < 2.5 {
        colors.warning
    } else {
        colors.error
    }
}

pub(super) fn draw(
    plot: Rc<Plot>,
    selected: Option<usize>,
    select: impl Fn(Rc<Plot>, usize, &mut App) + 'static,
) -> impl IntoElement {
    let label = |text: String, center| {
        div().absolute().right_0().top(center - SCROLL / 2.0).h(SCROLL).flex().items_center().child(text)
    };
    let labels = div()
        .relative()
        .w(px(44.0))
        .h_full()
        .child(label(format!("{:.0} ms", ms(plot.budget) * 3.0), UNIT))
        .child(label(format!("{:.1} ms", ms(plot.budget)), UNIT * 3.0))
        .child(label("Scroll".to_owned(), UNIT * 4.0 + SCROLL));
    let chart = canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, cx| {
            paint(&plot, selected, bounds, window, look::colors(cx));
            window.on_mouse_event(move |press: &MouseDownEvent, phase, window, cx| {
                if phase.bubble() && press.button == MouseButton::Left && hitbox.is_hovered(window) {
                    let fraction = (press.position.x - bounds.left()) / bounds.size.width;
                    if let Some(index) = plot.nearest(fraction) {
                        select(plot.clone(), index, cx);
                    }
                }
            });
        },
    );
    let bars = div().id("performance-chart").test_support().flex_1().h_full().hand().child(chart.size_full());
    h_flex().h(UNIT * 4.0 + SCROLL * 1.5).gap(Space::Small).child(labels).child(bars)
}

fn paint(plot: &Plot, selected: Option<usize>, bounds: Bounds<Pixels>, window: &mut Window, colors: &Colors) {
    let width = bounds.size.width;
    let step = width / f32::from(COLUMNS);
    let base = bounds.top() + UNIT * 4.0;
    let track = base + SCROLL - px(2.0);
    let mut rect = |x, y, w, h, color: Hsla| window.paint_quad(fill(Bounds::new(point(x, y), size(w, h)), color));
    rect(bounds.left(), track, width, px(4.0), colors.raised);
    for y in [base - UNIT, base - UNIT * 3.0] {
        for i in (0..COLUMNS).step_by(2) {
            rect(bounds.left() + step * f32::from(i), y, step, look::EDGE, colors.control_edge);
        }
    }
    for (i, column) in (0..COLUMNS).zip(&plot.columns) {
        let x = bounds.left() + step * f32::from(i);
        let chosen = selected == Some(usize::from(i));
        if chosen {
            rect(x - step, bounds.top(), step * 3.0, bounds.size.height, colors.raised_pressed);
        }
        if let Some(gap) = column.worst.and_then(|frame| frame.interval) {
            let normal = if chosen { colors.text } else { colors.text_faint };
            let color = ink(gap, plot.budget, colors, normal);
            let h = UNIT * gap.div_duration_f32(plot.budget).min(4.0);
            rect(x, base - h, step, h, color);
            if chosen {
                rect(x - step, base - h, step * 3.0, px(4.0), color);
            }
        }
        if column.scroll {
            rect(x, track, step, px(4.0), colors.current);
        }
    }
}
