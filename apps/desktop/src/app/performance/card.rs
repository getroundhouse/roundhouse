use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::{IconName, h_flex, v_flex};
use gpui_kit::{
    App, AppContext as _, Context, Div, DragMoveEvent, Empty, Entity, FrameSample, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Task, TestSupportExt as _,
    Window, div, px,
};
use look::{ButtonKind, ControlSize, Hand as _, Space, Type, Typeset as _};

use super::super::{AppView, TOP_STRIP};
use super::graph;
use super::history::{Plot, SPAN, ms};
use super::usage::{Sampler, Usage};
use crate::TogglePerformanceStats;

pub(in crate::app) fn toggle(
    _: &mut AppView,
    _: &TogglePerformanceStats,
    window: &mut Window,
    cx: &mut Context<AppView>,
) {
    window.set_frame_history(if window.frame_history().is_some() { Duration::ZERO } else { SPAN });
    cx.notify();
}

#[derive(Default)]
struct Position {
    left: bool,
    bottom: bool,
}

/// Pausing keeps the plot the person clicked, while the window still collects the frames to show on Resume.
struct Card {
    position: Position,
    paused: Option<(Rc<Plot>, usize)>,
    usage: Usage,
    _sampling: Task<()>,
}

impl Card {
    fn new(cx: &mut Context<Self>) -> Self {
        let sampling = cx.spawn(async |this, cx| {
            let mut sampler = Sampler::default();
            loop {
                let (usage, next) = cx.background_spawn(async move { (sampler.sample(), sampler) }).await;
                sampler = next;
                // The next ordinary draw picks up the reading. Notifying here would make an idle window draw.
                if this.update(cx, |card, _| card.usage = usage).is_err() {
                    break;
                }
                cx.background_executor().timer(Duration::from_secs(1)).await;
            }
        });
        Self { position: Position::default(), paused: None, usage: Usage::default(), _sampling: sampling }
    }
}

pub(in crate::app) fn panel(window: &mut Window, cx: &mut App) -> Option<impl IntoElement> {
    window.frame_history()?;
    let state = window.use_state(cx, |_, cx| Card::new(cx));
    let card = state.read(cx);
    let (plot, selected) = match &card.paused {
        Some((plot, index)) => (plot.clone(), Some(*index)),
        None => (Rc::new(Plot::new(window.frame_history()?, window.refresh_interval(cx), card.usage)), None),
    };
    let frame = selected.and_then(|i| plot.columns[i].worst);
    let colors = look::colors(cx);
    let header = h_flex().gap(Space::Small).child(heading(&plot, frame, window, cx)).child(control(
        plot.clone(),
        state.clone(),
        selected.is_some(),
    ));
    let panel = look::over(cx).absolute().occlude();
    let panel = if card.position.left { panel.left(Space::Small) } else { panel.right(Space::Small) };
    let panel = if card.position.bottom {
        panel.bottom(Space::Small)
    } else {
        panel.top(TOP_STRIP.height(window) + Space::Small.size())
    };
    let budget = plot.budget;
    let summary = summary(&plot, cx);
    let chart = graph::draw(plot, selected, {
        let state = state.clone();
        move |plot, index, cx| {
            state.update(cx, |card, cx| {
                card.paused = Some((plot, index));
                cx.notify();
            });
        }
    });
    // Two pixels per column, plus the labels, edge and padding. Fixed so the width never shifts as digits change.
    Some(
        panel
            .id("performance-stats")
            .test_support()
            .w(px(320.0))
            .flex()
            .flex_col()
            .p(Space::Medium)
            .gap(Space::Small)
            .typeset(Type::Detail, window)
            .text_color(colors.text_muted)
            .whitespace_nowrap()
            .child(header)
            .child(chart)
            .child(summary)
            .children(frame.map(|sample| details(sample, budget, window, cx)))
            .on_drag_move(move |event: &DragMoveEvent<MoveCard>, window, cx| {
                let at = event.event.position;
                let size = window.viewport_size();
                state.update(cx, |card, cx| {
                    card.position = Position { left: at.x < size.width / 2.0, bottom: at.y > size.height / 2.0 };
                    cx.notify();
                });
            }),
    )
}

fn summary(plot: &Plot, cx: &App) -> Div {
    let colors = look::colors(cx);
    let reading = |label, value: Option<String>| {
        h_flex()
            .gap(Space::XSmall)
            .child(label)
            .child(div().emphasis().text_color(colors.text).child(value.unwrap_or_else(|| "—".to_owned())))
    };
    h_flex()
        .justify_between()
        .child(reading("Missed", plot.missed_percent.map(|n| format!("{n:.1}%"))))
        .child(reading("CPU", plot.usage.cpu_percent.map(|n| format!("{n:.0}%"))))
        .child(reading("Memory", plot.usage.memory_bytes.map(|bytes| format!("{} MiB", bytes / 1_048_576))))
}

#[derive(Clone)]
struct MoveCard;

impl Render for MoveCard {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

fn heading(plot: &Plot, frame: Option<FrameSample>, window: &Window, cx: &App) -> impl IntoElement {
    let colors = look::colors(cx);
    let big = |words: String| div().typeset(Type::PageTitle, window).text_color(colors.text).child(words);
    let row = h_flex()
        .id("performance-header")
        .test_support()
        .grab()
        .flex_1()
        .justify_between()
        .on_drag(MoveCard, |_, _, _, cx| cx.new(|_| MoveCard));
    if let Some(frame) = frame {
        let gap = frame.interval.unwrap_or_default();
        return row
            .child(big(format!("{:.1} ms", ms(gap))).text_color(graph::ink(gap, plot.budget, colors, colors.text)))
            .child(if frame.scrolled { "Scroll input" } else { "No scroll input" });
    }
    let Some(fps) = plot.fps else { return row.child("Waiting for consecutive frames") };
    let number = |value: String| div().emphasis().child(value).text_color(colors.text);
    row.child(h_flex().gap(Space::XSmall).child(big(format!("{fps:.0}"))).child("FPS"))
        .child(h_flex().gap(Space::XSmall).child("p99").child(number(format!("{:.1}", ms(plot.p99)))))
        .child(h_flex().gap(Space::XSmall).child("Max").child(
            number(format!("{:.1} ms", ms(plot.peak))).text_color(graph::ink(
                plot.peak,
                plot.budget,
                colors,
                colors.text,
            )),
        ))
}

fn control(plot: Rc<Plot>, state: Entity<Card>, paused: bool) -> look::Button {
    let button = if paused {
        look::button("resume-frames", ButtonKind::Quiet, ControlSize::Small, "Resume").icon(IconName::Play)
    } else {
        look::icon_button("pause-frames", ButtonKind::Quiet, ControlSize::Small, IconName::Pause)
            .accessibility_label("Pause on slowest frame")
            .tooltip("Pause on slowest frame")
            .off(plot.slowest.is_none())
    };
    button.on_click(move |_, _, cx| {
        state.update(cx, |card, cx| {
            card.paused = if paused { None } else { plot.slowest.map(|i| (plot.clone(), i)) };
            cx.notify();
        });
    })
}

fn details(frame: FrameSample, budget: Duration, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let metric = |label, time: Option<Duration>| {
        let value = time.map_or_else(|| "—".to_owned(), |d| format!("{:.1} ms", ms(d)));
        let color = graph::ink(time.unwrap_or_default(), budget, colors, colors.text);
        v_flex()
            .flex_1()
            .child(label)
            .child(div().typeset(Type::Body, window).emphasis().text_color(color).child(value))
    };
    v_flex()
        .border_t(look::EDGE)
        .border_color(colors.edge)
        .pt(Space::Small)
        .gap(Space::XSmall)
        .child(
            h_flex()
                .child(metric("Draw", Some(frame.draw)))
                .child(metric("Submit", Some(frame.submit)))
                .child(metric("Main wait", frame.main_wait))
                .child(metric("Input", frame.input)),
        )
        .child(
            h_flex()
                .justify_between()
                .child(format!("Layout {:.1}", ms(frame.layout)))
                .child(format!("Prepaint {:.1}", ms(frame.prepaint)))
                .child(format!("Paint {:.1}", ms(frame.paint)))
                .child(format!("Updates {}", frame.invalidations)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui_kit::test]
    fn the_card_reads_memory_at_once_and_cpu_after_a_second_without_keeping_itself_alive(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let card = cx.new(Card::new);
        let usage = |cx: &gpui_kit::TestAppContext| cx.read_entity(&card, |card, _| card.usage);
        cx.run_until_parked();
        assert!(usage(cx).memory_bytes.is_some_and(|bytes| bytes > 0));
        assert_eq!(usage(cx).cpu_percent, None);
        cx.executor().advance_clock(Duration::from_millis(999));
        cx.run_until_parked();
        assert_eq!(usage(cx).cpu_percent, None);
        cx.executor().advance_clock(Duration::from_millis(1));
        cx.run_until_parked();
        assert!(usage(cx).cpu_percent.is_some());

        let weak = card.downgrade();
        drop(card);
        cx.run_until_parked();
        assert!(weak.upgrade().is_none());
    }
}
