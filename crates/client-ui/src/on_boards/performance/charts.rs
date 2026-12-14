use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    App, Bounds, Div, Hsla, IntoElement, ParentElement as _, PathBuilder, Pixels, Styled as _, Window, canvas, div,
    fill, point, px, size,
};
use look::{Space, Strength};

// Five seconds, sampled every tenth of a second. A burst of traffic peaks at the frame selected two seconds ago.
const SELECTED: u16 = 30;
const RTT_MS: [u16; 51] = [
    27, 28, 31, 32, 29, 33, 29, 26, 27, 31, 28, 26, 29, 30, 31, 44, 51, 40, 34, 30, 32, 28, 26, 31, 30, 29, 32, 37, 44,
    78, 108, 87, 65, 56, 41, 39, 34, 29, 32, 30, 28, 28, 32, 34, 42, 38, 32, 31, 28, 30, 32,
];
const DOWN_KB: [u16; 51] = [
    80, 120, 80, 280, 480, 380, 650, 470, 250, 60, 110, 70, 250, 780, 1230, 1640, 710, 410, 520, 180, 80, 0, 0, 110,
    180, 520, 780, 1500, 2350, 3100, 3820, 2800, 1360, 580, 510, 230, 90, 50, 0, 70, 280, 640, 820, 1420, 1150, 780,
    450, 860, 1210, 930, 1420,
];
const UP_KB: [u16; 51] = [
    20, 35, 120, 270, 160, 70, 25, 20, 30, 25, 330, 625, 310, 80, 60, 30, 120, 420, 210, 180, 25, 0, 0, 40, 120, 380,
    520, 420, 120, 240, 310, 170, 80, 45, 25, 170, 375, 185, 25, 40, 150, 360, 150, 85, 40, 30, 40, 90, 210, 95, 38,
];

// Match the frame chart's label column so each instant sits at the same horizontal position on all three tracks.
const LABEL_WIDTH: Pixels = px(44.0);

pub(super) fn times(paused: bool, cx: &App) -> Div {
    let colors = look::colors(cx);
    let labels = ["−5s", "−4s", "−3s", "−2s", "−1s", "Now"];
    // Space the ticks equally regardless of label width, keeping the first and last labels inside the plot.
    let ticks = (0..=5_u16).zip(labels).map(|(i, label)| {
        let ink = if paused && i * 10 == SELECTED { colors.current } else { colors.text_muted };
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

pub(super) fn chart(series: Series, paused: bool) -> impl IntoElement {
    let scale = match series {
        Series::Frames => "60 ms",
        Series::Requests => "200 ms",
        Series::Latency => "120 ms",
        Series::Traffic => "4 MB/s",
    };
    let labels = v_flex().w(LABEL_WIDTH).h_full().items_end().justify_between().child(scale).child("0");
    let plot = canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| {
            let colors = look::colors(cx);
            let mut bar = |x, y, w, h, color| window.paint_quad(fill(Bounds::new(point(x, y), size(w, h)), color));
            let step = bounds.size.width / 50.0;
            let height = bounds.size.height;
            for i in 0..=5_u16 {
                bar(bounds.left() + f32::from(i) * step * 10.0, bounds.top(), look::EDGE, height, colors.edge);
            }
            bar(bounds.left(), bounds.bottom(), bounds.size.width, look::EDGE, colors.control_edge);
            paint(series, paused, bounds, window, cx);
        },
    );
    h_flex().gap(Space::Small).h(px(44.0)).child(labels).child(plot.flex_1().h_full())
}

// The same five seconds in every row. A zero in the requests series is an interval with no reply.
const REQUEST_MS: [u16; 51] = [
    16, 22, 0, 30, 52, 27, 19, 41, 34, 0, 42, 31, 20, 28, 56, 86, 34, 24, 0, 27, 18, 0, 0, 32, 23, 30, 34, 52, 42, 78,
    186, 112, 68, 42, 30, 29, 34, 0, 0, 21, 28, 35, 45, 0, 52, 28, 0, 43, 35, 18, 23,
];

pub(super) fn scroll_input() -> impl IntoElement {
    let track = canvas(
        |_, _, _| (),
        |bounds, (), window, cx| {
            let colors = look::colors(cx);
            window.paint_quad(fill(bounds, colors.raised));
            let step = bounds.size.width / 50.0;
            for (start, count) in [(2_u16, 4_u16), (12, 4), (27, 9), (40, 2), (45, 3)] {
                let origin = point(bounds.left() + step * f32::from(start), bounds.top());
                let span = size(step * f32::from(count), bounds.size.height);
                window.paint_quad(fill(Bounds::new(origin, span), colors.current));
            }
        },
    );
    h_flex().gap(Space::Small).child(div().w(LABEL_WIDTH).text_right().child("Scroll")).child(track.flex_1().h(px(4.0)))
}

pub(super) fn sparkline(series: Series, paused: bool) -> impl IntoElement {
    canvas(|_, _, _| (), move |bounds, (), window, cx| paint(series, paused, bounds, window, cx)).flex_1().h(px(26.0))
}

fn paint(series: Series, paused: bool, bounds: Bounds<Pixels>, window: &mut Window, cx: &App) {
    let colors = look::colors(cx);
    if paused {
        let x = bounds.left() + bounds.size.width * (f32::from(SELECTED) / 50.0);
        let cursor = |left, width| Bounds::new(point(left, bounds.top()), size(width, bounds.size.height));
        window.paint_quad(fill(cursor(x - px(3.0), px(6.0)), colors.raised_pressed));
        window.paint_quad(fill(cursor(x, look::EDGE), colors.text_muted));
    }
    match series {
        Series::Frames | Series::Requests => {
            let step = bounds.size.width / 51.0;
            for i in 0..=50_u16 {
                let (share, ink) = if series == Series::Frames {
                    let (ms, color) = match i {
                        SELECTED => (52.4, colors.error),
                        6 | 15 | 29 | 40 | 46 => (31.6, colors.warning),
                        _ => (16.0 + f32::from(i % 4) * 0.5, colors.text_faint),
                    };
                    (ms / 60.0, color)
                } else {
                    (f32::from(REQUEST_MS[usize::from(i)]) / 200.0, colors.current)
                };
                let height = bounds.size.height * share;
                let origin = point(bounds.left() + step * f32::from(i), bounds.bottom() - height);
                window.paint_quad(fill(Bounds::new(origin, size(step * 0.75, height)), ink));
            }
        }

        Series::Latency => trace(bounds, &RTT_MS, 120.0, colors.current, paused, window),
        Series::Traffic => {
            trace(bounds, &DOWN_KB, 4000.0, colors.current, paused, window);
            trace(bounds, &UP_KB, 4000.0, colors.text_muted, paused, window);
        }
    }
}

fn trace(bounds: Bounds<Pixels>, data: &[u16; 51], scale: f32, ink: Hsla, paused: bool, window: &mut Window) {
    let at = |i: u16| {
        point(
            bounds.left() + bounds.size.width * (f32::from(i) / 50.0),
            bounds.bottom() - bounds.size.height * (f32::from(data[usize::from(i)]) / scale),
        )
    };
    let mut line = PathBuilder::stroke(px(1.5));
    let mut area = PathBuilder::fill();
    area.move_to(bounds.bottom_left());
    line.move_to(at(0));
    for i in 0..=50 {
        area.line_to(at(i));
        if i != 0 {
            line.line_to(at(i));
        }
    }
    area.line_to(bounds.bottom_right());
    area.close();
    if let Ok(fill) = area.build() {
        window.paint_path(fill, Strength::Soft.of(ink));
    }
    if let Ok(stroke) = line.build() {
        window.paint_path(stroke, ink);
    }
    if paused {
        let p = at(SELECTED);
        window.paint_quad(fill(Bounds::new(p - point(px(2.5), px(2.5)), size(px(5.0), px(5.0))), ink));
    }
}
