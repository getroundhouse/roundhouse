use std::time::Duration;

use client_core::diagnostics::Path;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{App, Div, Hsla, ParentElement as _, Styled as _, Window, div, px};
use look::{Lined as _, RowSize, Space, Type, Typeset as _, Width};

use super::card::View;
use super::charts::{Series, chart, ink, scroll_input, sparkline, times};
use super::history::ms;
use super::popover::StatsArea;

pub(super) fn panel(view: &View, window: &Window, cx: &App) -> Div {
    let readings = match view.area {
        StatsArea::Overview => overview(view, window, cx),
        StatsArea::Frames => frames(view, window, cx),
        StatsArea::Network => network(view, window, cx),
        StatsArea::Requests => requests(view, window, cx),
    };
    // Reserve the tallest view's space so the time controls stay put above a bottom corner.
    readings.typeset(Type::Detail, window).min_h(px(220.0)).justify_between()
}

fn show(text: Option<String>) -> String {
    text.unwrap_or_else(|| "—".to_owned())
}

pub(super) fn value(name: &'static str, text: Option<String>, cx: &App) -> Div {
    h_flex().gap(Space::XSmall).child(name).child(div().emphasis().text_color(look::colors(cx).text).child(show(text)))
}

fn reading(name: &'static str, text: Option<String>, window: &Window, cx: &App) -> Div {
    if Width::of(window) == Width::Compact {
        h_flex()
            .gap(Space::XSmall)
            .child(name)
            .child(div().typeset(Type::Body, window).emphasis().text_color(look::colors(cx).text).child(show(text)))
    } else {
        value(name, text, cx)
    }
}

fn column(name: &'static str, text: Option<String>, ink: Hsla, window: &Window) -> Div {
    v_flex().child(name).child(div().typeset(Type::Body, window).emphasis().text_color(ink).child(show(text)))
}

fn route(path: Option<Path>) -> &'static str {
    match path {
        Some(Path::DirectV4) => "Direct · IPv4",
        Some(Path::DirectV6) => "Direct · IPv6",
        Some(Path::Loopback) => "Loopback",
        Some(Path::Relay) => "Relay",
        None => "—",
    }
}

fn duration(d: Duration) -> String {
    if d.as_secs() > 0 {
        format!("{:.1} s", d.as_secs_f64())
    } else if d.as_millis() == 0 && !d.is_zero() {
        "<1 ms".to_owned()
    } else {
        format!("{:.0} ms", ms(d))
    }
}

fn frame_time(d: Duration) -> String {
    if d.as_millis() >= 100 { duration(d) } else { format!("{:.1} ms", ms(d)) }
}

fn overview(view: &View, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let plot = &view.plot;
    let net = plot.reading(view.selected);
    let frames = &plot.frames;
    let fps = match view.selected {
        Some(i) => frames.columns[i].worst.and_then(|frame| frame.interval).map(frame_time),
        None => frames.fps.map(|fps| format!("{fps:.0} FPS")),
    };
    let missed = show(frames.missed_percent.map(|n| format!("{n:.1}% missed")));
    let rtt = net.rtt.map(|d| format!("{} RTT", duration(d)));
    let p95 = plot.p95.map(|d| format!("{} p95", duration(d)));
    let rows = [
        (StatsArea::Frames, missed, Series::Frames, fps),
        (StatsArea::Network, route(net.path).to_owned(), Series::Latency, rtt),
        (StatsArea::Requests, format!("{} pending", net.pending.count), Series::Requests, p95),
    ];
    let overview = v_flex().gap(Space::XSmall).children(rows.into_iter().enumerate().map(
        |(index, (area, detail, series, number))| {
            let name = div().text_color(colors.text).child(area.name());
            let detail = div().typeset(Type::Detail, window).child(detail);
            let number = div().text_right().text_color(colors.text).emphasis().child(show(number));
            let row = h_flex()
                .w_full()
                .gap(Space::Small)
                .child(v_flex().w(px(80.0)).child(name).child(detail))
                .child(sparkline(series, view))
                .child(number.w(px(84.0)));
            look::list_row(("overview-row", index), RowSize::Regular)
                .wraps()
                .button(area.name())
                .on_click(view.open(area))
                .child(row)
        },
    ));
    overview.child(traffic(view, window, cx))
}

fn frames(view: &View, window: &Window, cx: &App) -> Div {
    let frames = &view.plot.frames;
    let headline = h_flex()
        .justify_between()
        .child(reading("FPS", frames.fps.map(|n| format!("{n:.0}")), window, cx))
        .child(reading("p99", frames.fps.map(|_| frame_time(frames.p99)), window, cx))
        .child(reading("Missed", frames.missed_percent.map(|n| format!("{n:.1}%")), window, cx));
    let colors = look::colors(cx);
    let frame = view.selected.or(frames.slowest).and_then(|i| frames.columns[i].worst);
    let gap = frame.and_then(|f| f.interval);
    let color = |time: Option<Duration>| ink(time.unwrap_or_default(), frames.budget, colors, colors.text);
    let selection = h_flex()
        .justify_between()
        .child(
            h_flex()
                .gap(Space::XSmall)
                .child(if view.selected.is_some() { "Selected" } else { "Slowest" })
                .child(div().text_color(color(gap)).emphasis().child(show(gap.map(frame_time)))),
        )
        .child(frame.map_or("", |f| if f.scrolled { "Scroll input" } else { "No scroll input" }));
    let stages = [
        ("Draw", frame.map(|f| f.draw)),
        ("Submit", frame.map(|f| f.submit)),
        ("Main wait", frame.and_then(|f| f.main_wait)),
        ("Input", frame.and_then(|f| f.input)),
    ];
    let durations = h_flex()
        .justify_between()
        .children(stages.map(|(name, time)| column(name, time.map(frame_time), color(time), window)));
    let details = h_flex().justify_between().children(
        frame
            .map(|f| {
                [
                    format!("Layout {:.1}", ms(f.layout)),
                    format!("Prepaint {:.1}", ms(f.prepaint)),
                    format!("Paint {:.1}", ms(f.paint)),
                    format!("Updates {}", f.invalidations),
                ]
            })
            .into_iter()
            .flatten(),
    );
    v_flex()
        .gap(Space::Small)
        .child(headline)
        .child(v_flex().child(chart(Series::Frames, view)).child(scroll_input(view)).child(times(view.selected, cx)))
        .child(selection)
        .child(durations)
        .child(details)
}

pub(super) fn rate(n: f32) -> String {
    if n >= 1_000_000_000.0 {
        format!("{:.2} GB/s", n / 1_000_000_000.0)
    } else if n >= 1_000_000.0 {
        format!("{:.2} MB/s", n / 1_000_000.0)
    } else if n >= 1000.0 {
        format!("{:.0} KB/s", n / 1000.0)
    } else {
        format!("{n:.0} B/s")
    }
}

fn traffic(view: &View, window: &Window, cx: &App) -> Div {
    let net = view.plot.reading(view.selected);
    h_flex()
        .justify_between()
        .child(reading("Download", net.down.map(rate), window, cx).text_color(look::colors(cx).current))
        .child(reading("Upload", net.up.map(rate), window, cx))
}

fn network(view: &View, window: &Window, cx: &App) -> Div {
    let plot = &view.plot;
    let net = plot.reading(view.selected);
    let route = h_flex().justify_between().child(route(net.path)).child(value(
        "Reconnects",
        Some(plot.reconnects.to_string()),
        cx,
    ));
    let latency = h_flex()
        .justify_between()
        .child(reading("RTT", net.rtt.map(duration), window, cx))
        .child(reading("Variation", plot.variation.map(duration), window, cx))
        .child(reading("TX loss", plot.loss.map(|n| format!("{n:.1}%")), window, cx));
    v_flex()
        .gap(Space::Small)
        .child(route)
        .child(latency)
        .child(chart(Series::Latency, view))
        .child(traffic(view, window, cx))
        .child(chart(Series::Traffic, view))
        .child(times(view.selected, cx))
}

fn requests(view: &View, window: &Window, cx: &App) -> Div {
    let pending = view.plot.reading(view.selected).pending;
    let summary = h_flex()
        .justify_between()
        .child(reading("p95", view.plot.p95.map(duration), window, cx))
        .child(reading("Pending", Some(pending.count.to_string()), window, cx))
        .child(reading("Oldest", pending.oldest.map(duration), window, cx));
    v_flex()
        .gap(Space::Small)
        .child(summary)
        .child(chart(Series::Requests, view))
        .child(times(view.selected, cx))
        .child(breakdown(view, window, cx))
}

fn breakdown(view: &View, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let plot = &view.plot;
    let (label, call) = match view.selected {
        Some(i) => ("Selected", plot.requests[i]),
        None => ("Slowest request", plot.slowest),
    };
    let steps = [
        ("Queued", call.and_then(|c| c.queued)),
        ("First byte", call.and_then(|c| c.first_byte)),
        ("Download", call.and_then(|c| c.download)),
        ("Decode", call.and_then(|c| c.decode)),
    ];
    let count = |n, one, many| format!("{n} {}", if n == 1 { one } else { many });
    let totals = h_flex()
        .justify_between()
        .child(count(plot.count, "request", "requests"))
        .child(count(plot.retries, "retry", "retries"))
        .child(count(plot.timeouts, "timeout", "timeouts"));
    v_flex()
        .line_over(cx)
        .pt(Space::Small)
        .gap(Space::Small)
        .child(totals)
        .child(
            h_flex()
                .gap(Space::Small)
                .child(div().flex_none().child(label))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .text_right()
                        .truncate()
                        .emphasis()
                        .text_color(colors.text)
                        .child(show(call.map(|c| c.name.to_owned()))),
                )
                .children(
                    call.map(|c| div().flex_none().emphasis().text_color(colors.text).child(duration(c.elapsed))),
                ),
        )
        .child(
            h_flex()
                .justify_between()
                .children(steps.map(|(name, time)| column(name, time.map(duration), colors.text, window))),
        )
}
