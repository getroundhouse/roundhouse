use std::time::Duration;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    App, Bounds, Div, HitboxBehavior, Hsla, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent,
    ParentElement as _, PathBuilder, Pixels, Styled as _, TestSupportExt as _, Window, canvas, div, fill, point, px,
    size,
};
use look::{Colors, Hand as _, Space, Strength};

use super::card::View;
use super::history::{COLUMNS, late};
use super::metrics::Snapshot;
use super::readings::rate;

const LABEL_WIDTH: Pixels = px(44.0);

pub(super) fn times(selected: Option<usize>, cx: &App) -> Div {
    let colors = look::colors(cx);
    let labels = ["−5s", "−4s", "−3s", "−2s", "−1s", "Now"];
    let ticks = (0..=5_u16).zip(labels).map(|(i, label)| {
        let marked = selected.is_some_and(|s| (s + 1).abs_diff(usize::from(i) * 10) <= 4);
        let ink = if marked { colors.current } else { colors.text_muted };
        let tick = h_flex().w(px(0.0));
        let tick = match i {
            0 => tick,
            5 => tick.justify_end(),
            _ => tick.justify_center(),
        };
        tick.child(div().flex_none().text_color(ink).child(label))
    });
    h_flex().pl(LABEL_WIDTH + Space::Small.size()).justify_between().children(ticks)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Series {
    Frames,
    Requests,
    Latency,
    Traffic,
}

impl Series {
    fn sample(self, plot: &Snapshot, i: usize) -> Option<f32> {
        let millis = |d: Duration| d.as_secs_f32() * 1000.0;
        match self {
            Self::Frames => plot.frames.columns[i].worst?.interval.map(millis),
            Self::Requests => Some(millis(plot.requests[i]?.elapsed)),
            Self::Latency => plot.readings[i].as_ref()?.rtt.map(millis),
            Self::Traffic => plot.readings[i].as_ref()?.down,
        }
    }

    fn scale(self, plot: &Snapshot) -> f32 {
        let peak = (0..usize::from(COLUMNS)).filter_map(|i| self.sample(plot, i)).fold(0.0, f32::max);
        let peak = match self {
            Self::Traffic => plot.readings.iter().flatten().filter_map(|s| s.up).fold(peak, f32::max),
            Self::Frames | Self::Requests | Self::Latency => peak,
        }
        .max(1.0);
        let unit = 10_f32.powf(peak.log10().floor());
        (peak / unit).ceil() * unit
    }

    fn nearest(self, plot: &Snapshot, fraction: f32) -> Option<usize> {
        if self == Self::Frames {
            return plot.frames.nearest(fraction);
        }
        let x = fraction * f32::from(COLUMNS);
        let distance = |i| (f32::from(i) + 0.5 - x).abs();
        (0..COLUMNS)
            .filter(|&i| self.sample(plot, usize::from(i)).is_some())
            .min_by(|&a, &b| distance(a).total_cmp(&distance(b)))
            .map(usize::from)
    }
}

fn label(series: Series, scale: f32) -> String {
    match series {
        Series::Traffic => rate(scale).replace(".00 ", " "),
        _ if scale >= 1000.0 => format!("{} s", scale / 1000.0),
        Series::Frames | Series::Requests | Series::Latency => format!("{scale:.0} ms"),
    }
}

pub(super) fn chart(series: Series, view: &View) -> impl IntoElement {
    let view = view.clone();
    let scale = series.scale(&view.plot);
    let labels = v_flex().w(LABEL_WIDTH).h_full().items_end().justify_between().child(label(series, scale)).child("0");
    let plot = canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, cx| {
            let colors = look::colors(cx);
            let mut bar = |x, y, w, h, color| window.paint_quad(fill(Bounds::new(point(x, y), size(w, h)), color));
            let step = bounds.size.width / 5.0;
            for i in 0..=5_u16 {
                bar(bounds.left() + f32::from(i) * step, bounds.top(), look::EDGE, bounds.size.height, colors.edge);
            }
            bar(bounds.left(), bounds.bottom(), bounds.size.width, look::EDGE, colors.control_edge);
            paint(series, &view, scale, bounds, window, cx);
            window.on_mouse_event(move |press: &MouseDownEvent, phase, window, cx| {
                if phase.bubble() && press.button == MouseButton::Left && hitbox.is_hovered(window) {
                    let fraction = (press.position.x - bounds.left()) / bounds.size.width;
                    if let Some(index) = series.nearest(&view.plot, fraction) {
                        view.select(Some(index), cx);
                    }
                }
            });
        },
    );
    let id = if series == Series::Traffic { "traffic-chart" } else { "performance-chart" };
    let bars = div().id(id).test_support().hand().flex_1().h_full().child(plot.size_full());
    h_flex().gap(Space::Small).h(px(44.0)).child(labels).child(bars)
}

pub(super) fn scroll_input(view: &View) -> impl IntoElement {
    let plot = view.plot.clone();
    let track = canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| {
            let colors = look::colors(cx);
            window.paint_quad(fill(bounds, colors.raised));
            let step = bounds.size.width / f32::from(COLUMNS);
            for (i, column) in (0..COLUMNS).zip(&plot.frames.columns) {
                if column.scroll {
                    let origin = point(bounds.left() + step * f32::from(i), bounds.top());
                    window.paint_quad(fill(Bounds::new(origin, size(step, bounds.size.height)), colors.current));
                }
            }
        },
    );
    h_flex().gap(Space::Small).child(div().w(LABEL_WIDTH).text_right().child("Scroll")).child(track.flex_1().h(px(4.0)))
}

pub(super) fn sparkline(series: Series, view: &View) -> impl IntoElement {
    let view = view.clone();
    canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| paint(series, &view, series.scale(&view.plot), bounds, window, cx),
    )
    .flex_1()
    .h(px(26.0))
}

pub(super) fn ink(time: Duration, budget: Duration, colors: &Colors, normal: Hsla) -> Hsla {
    if !late(time, budget) {
        normal
    } else if time.div_duration_f64(budget) < 2.5 {
        colors.warning
    } else {
        colors.error
    }
}

fn paint(series: Series, view: &View, scale: f32, bounds: Bounds<Pixels>, window: &mut Window, cx: &App) {
    let colors = look::colors(cx);
    let step = bounds.size.width / f32::from(COLUMNS);
    if let Some(i) = view.selected.and_then(|i| u16::try_from(i).ok()) {
        let x = bounds.left() + step * (f32::from(i) + 0.5);
        let cursor = |left, width| Bounds::new(point(left, bounds.top()), size(width, bounds.size.height));
        window.paint_quad(fill(cursor(x - px(3.0), px(6.0)), colors.raised_pressed));
        window.paint_quad(fill(cursor(x, look::EDGE), colors.text_muted));
    }
    let plot = &view.plot;
    match series {
        Series::Frames | Series::Requests => {
            for i in 0..COLUMNS {
                let index = usize::from(i);
                let Some(n) = series.sample(plot, index) else { continue };
                let color = if series == Series::Frames {
                    let time = plot.frames.columns[index].worst.and_then(|f| f.interval).unwrap_or_default();
                    ink(time, plot.frames.budget, colors, colors.text_faint)
                } else {
                    colors.current
                };
                let height = (bounds.size.height * (n / scale)).max(look::EDGE);
                let origin = point(bounds.left() + step * (f32::from(i) + 0.125), bounds.bottom() - height);
                window.paint_quad(fill(Bounds::new(origin, size(step * 0.75, height)), color));
            }
        }
        Series::Latency | Series::Traffic => {
            trace(bounds, |i| series.sample(plot, i), scale, colors.current, view.selected, window);
            if series == Series::Traffic {
                trace(bounds, |i| plot.readings[i].as_ref()?.up, scale, colors.text_muted, view.selected, window);
            }
        }
    }
}

fn trace(
    bounds: Bounds<Pixels>,
    sample: impl Fn(usize) -> Option<f32>,
    scale: f32,
    ink: Hsla,
    selected: Option<usize>,
    window: &mut Window,
) {
    let step = bounds.size.width / f32::from(COLUMNS);
    let at = |i: u16| {
        let n = sample(usize::from(i))?;
        Some(point(bounds.left() + step * (f32::from(i) + 0.5), bounds.bottom() - bounds.size.height * (n / scale)))
    };
    let mut i = 0;
    while i < COLUMNS {
        let Some(first) = at(i) else {
            i += 1;
            continue;
        };
        let mut line = PathBuilder::stroke(px(1.5));
        let mut area = PathBuilder::fill();
        area.move_to(point(first.x, bounds.bottom()));
        line.move_to(first);
        let mut last = first;
        while i < COLUMNS
            && let Some(p) = at(i)
        {
            area.line_to(p);
            if p != first {
                line.line_to(p);
            }
            last = p;
            i += 1;
        }
        if first == last {
            window.paint_quad(fill(Bounds::new(first - point(px(1.0), px(1.0)), size(px(2.0), px(2.0))), ink));
            continue;
        }
        area.line_to(point(last.x, bounds.bottom()));
        area.close();
        if let Ok(fill) = area.build() {
            window.paint_path(fill, Strength::Soft.of(ink));
        }
        if let Ok(stroke) = line.build() {
            window.paint_path(stroke, ink);
        }
    }
    if let Some(p) = selected.and_then(|i| u16::try_from(i).ok()).and_then(at) {
        window.paint_quad(fill(Bounds::new(p - point(px(2.5), px(2.5)), size(px(5.0), px(5.0))), ink));
    }
}
