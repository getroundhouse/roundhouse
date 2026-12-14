use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{App, Div, Hsla, ParentElement as _, Styled as _, Window, div, px};
use look::{Lined as _, RowSize, Space, Type, Typeset as _, Width};

use super::charts::{Series, chart, scroll_input, sparkline, times};
use super::popover::StatsArea;

pub(super) fn panel(area: StatsArea, paused: bool, window: &Window, cx: &App) -> Div {
    let readings = match area {
        StatsArea::Overview => overview(paused, window, cx),
        StatsArea::Frames => frames(paused, window, cx),
        StatsArea::Network => network(paused, window, cx),
        StatsArea::Requests => requests(paused, window, cx),
    };
    // Reserve the tallest view's space so the time controls stay put above a bottom corner.
    readings.typeset(Type::Detail, window).min_h(px(220.0)).justify_between()
}

pub(super) fn value(name: &'static str, text: &'static str, cx: &App) -> Div {
    h_flex().gap(Space::XSmall).child(name).child(div().emphasis().text_color(look::colors(cx).text).child(text))
}

fn reading(name: &'static str, text: &'static str, window: &Window, cx: &App) -> Div {
    if Width::of(window) == Width::Compact {
        h_flex()
            .gap(Space::XSmall)
            .child(name)
            .child(div().typeset(Type::Body, window).emphasis().text_color(look::colors(cx).text).child(text))
    } else {
        value(name, text, cx)
    }
}

fn column(name: &'static str, text: &'static str, ink: Hsla, window: &Window) -> Div {
    v_flex().child(name).child(div().typeset(Type::Body, window).emphasis().text_color(ink).child(text))
}

fn overview(paused: bool, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let rows = [
        (StatsArea::Frames, "2.4% missed", Series::Frames, if paused { "52.4 ms" } else { "59 FPS" }),
        (StatsArea::Network, "Direct · IPv4", Series::Latency, if paused { "108 ms RTT" } else { "32 ms RTT" }),
        (StatsArea::Requests, if paused { "7 pending" } else { "3 pending" }, Series::Requests, "86 ms p95"),
    ];
    let overview = v_flex().gap(Space::XSmall).children(rows.into_iter().enumerate().map(
        |(index, (area, detail, series, number))| {
            let name = div().text_color(colors.text).child(area.name());
            let detail = div().typeset(Type::Detail, window).child(detail);
            let ink = if paused && area == StatsArea::Frames { colors.error } else { colors.text };
            let number = div().text_right().text_color(ink).emphasis().child(number);
            let row = h_flex()
                .w_full()
                .gap(Space::Small)
                .child(v_flex().w(px(80.0)).child(name).child(detail))
                .child(sparkline(series, paused))
                .child(number.w(px(84.0)));
            look::list_row(("overview-row", index), RowSize::Regular).wraps().listed(area.name()).child(row)
        },
    ));
    overview.child(traffic(paused, window, cx))
}

fn frames(paused: bool, window: &Window, cx: &App) -> Div {
    let headline = h_flex()
        .justify_between()
        .child(reading("FPS", "59", window, cx))
        .child(reading("p99", "31.6 ms", window, cx))
        .child(reading("Missed", "2.4%", window, cx));
    let colors = look::colors(cx);
    let selection = h_flex()
        .justify_between()
        .child(
            h_flex()
                .gap(Space::XSmall)
                .child(if paused { "Selected" } else { "Slowest" })
                .child(div().text_color(colors.error).emphasis().child("52.4 ms")),
        )
        .child("Scroll input");
    let stages = [
        ("Draw", "14.1 ms", colors.text),
        ("Submit", "5.6 ms", colors.text),
        ("Main wait", "31.9 ms", colors.warning),
        ("Input", "50.4 ms", colors.error),
    ];
    let durations =
        h_flex().justify_between().children(stages.map(|(name, time, ink)| column(name, time, ink, window)));
    let details =
        h_flex().justify_between().child("Layout 5.7").child("Prepaint 5.3").child("Paint 3.1").child("12 updates");
    v_flex()
        .gap(Space::Small)
        .child(headline)
        .child(v_flex().child(chart(Series::Frames, paused)).child(scroll_input()).child(times(paused, cx)))
        .child(selection)
        .child(durations)
        .child(details)
}

fn traffic(paused: bool, window: &Window, cx: &App) -> Div {
    h_flex()
        .justify_between()
        .child(
            reading("Download", if paused { "3.82 MB/s" } else { "1.42 MB/s" }, window, cx)
                .text_color(look::colors(cx).current),
        )
        .child(reading("Upload", if paused { "310 KB/s" } else { "38 KB/s" }, window, cx))
}

fn network(paused: bool, window: &Window, cx: &App) -> Div {
    let route = h_flex().justify_between().child("Direct · IPv4").child(value("Reconnects", "0", cx));
    let latency = h_flex()
        .justify_between()
        .child(reading("RTT", if paused { "108 ms" } else { "32 ms" }, window, cx))
        .child(reading("Variation", "6 ms", window, cx))
        .child(reading("TX loss", "0.2%", window, cx));
    v_flex()
        .gap(Space::Small)
        .child(route)
        .child(latency)
        .child(chart(Series::Latency, paused))
        .child(traffic(paused, window, cx))
        .child(chart(Series::Traffic, paused))
        .child(times(paused, cx))
}

fn requests(paused: bool, window: &Window, cx: &App) -> Div {
    let summary = h_flex()
        .justify_between()
        .child(reading("p95", "86 ms", window, cx))
        .child(reading("Pending", if paused { "7" } else { "3" }, window, cx))
        .child(reading("Oldest", if paused { "186 ms" } else { "124 ms" }, window, cx));
    v_flex()
        .gap(Space::Small)
        .child(summary)
        .child(chart(Series::Requests, paused))
        .child(times(paused, cx))
        .child(breakdown(window, cx))
}

fn breakdown(window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let steps = [("Queued", "8 ms"), ("First byte", "112 ms"), ("Download", "54 ms"), ("Decode", "12 ms")];
    v_flex()
        .line_over(cx)
        .pt(Space::Small)
        .gap(Space::Small)
        .child(h_flex().justify_between().child("42 requests").child("1 retry").child("0 timeouts"))
        .child(
            h_flex()
                .justify_between()
                .child("Slowest request")
                .child(div().emphasis().text_color(colors.text).child("Open diff · 186 ms")),
        )
        .child(h_flex().justify_between().children(steps.map(|(name, time)| column(name, time, colors.text, window))))
}
