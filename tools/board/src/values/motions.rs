use std::time::Duration;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, div, px};
use look::{Corner, Shaped as _, Space, Type, Typeset as _};

use super::table::Columns;

/// Its names as wide as the longest on one line, and its samples long enough for the longest bar, with room after it.
const COLUMNS: Columns = Columns { name: 130.0, sample: 520.0, written: 60.0, row: 40.0 };
/// Neither is a change from one value to another, so `look::motion::ALL` has neither.
const WAIT: (&str, Duration) = ("REST", look::motion::REST);
const PACE: (&str, Duration) = ("WORKING", look::motion::WORKING);
const PLOT_WIDE: f32 = 200.0;
const PLOT_TALL: f32 = 100.0;
const DOT: f32 = 2.0;
/// Close enough that the dots touch where the curve is steepest.
const DOTS: u16 = 400;

/// A pixel long for each millisecond.
fn bar(time: Duration) -> Div {
    div().w(px(time.as_secs_f32() * 1000.0)).h(Space::Small.size()).corners(Corner::InlineControl)
}

/// How far a change has gone, upward, against how much of its time has passed, across.
fn plot(along: fn(f32) -> f32, cx: &App) -> Div {
    let colors = look::colors(cx);
    let dot = |step: u16| {
        let share = f32::from(step) / f32::from(DOTS);
        let (across, up) = (share * PLOT_WIDE, along(share) * PLOT_TALL);
        div()
            .absolute()
            .left(px(across - DOT / 2.0))
            .top(px(PLOT_TALL - up - DOT / 2.0))
            .size(px(DOT))
            .rounded_full()
            .bg(colors.current)
    };
    div()
        .relative()
        .flex_none()
        .w(px(PLOT_WIDE))
        .h(px(PLOT_TALL))
        .border_l_1()
        .border_b_1()
        .border_color(colors.edge)
        .children((0..=DOTS).map(dot))
}

/// Every duration as a bar a pixel long for each millisecond, then the wait and the pace.
pub(super) fn durations(window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let sample = || h_flex().w(px(COLUMNS.sample)).flex_none().gap(Space::Large);
    let change = |&motion: &(&str, Duration)| {
        let [name, time] = look::motion::written(motion);
        COLUMNS.row(name, sample().child(bar(motion.1).bg(colors.current)), time, window, cx)
    };
    // Hollow, since nothing moves while it waits.
    let [name, time] = look::motion::written(WAIT);
    let wait = COLUMNS.row(name, sample().child(bar(WAIT.1).border_1().border_color(colors.current)), time, window, cx);
    let [name, time] = look::motion::written(PACE);
    let pace = COLUMNS.row(
        name,
        sample().child(said("One full turn, too long to draw at this scale", window, cx)),
        time,
        window,
        cx,
    );
    COLUMNS.of(look::motion::ALL.iter().map(change).chain([wait, pace]), cx)
}

pub(super) fn curve(window: &Window, cx: &App) -> Div {
    let sample = |caption, along: fn(f32) -> f32| {
        v_flex().gap(Space::Small).child(plot(along, cx)).child(said(caption, window, cx))
    };
    h_flex()
        .gap(Space::XXLarge)
        .child(sample("Ease out · most transitions", look::motion::along))
        .child(sample("Lift · the first prompt", look::motion::lift))
}

/// Faint words saying what a sample shows, or why there's none.
fn said(says: &'static str, window: &Window, cx: &App) -> Div {
    div().typeset(Type::Detail, window).text_color(look::colors(cx).text_faint).child(says)
}
