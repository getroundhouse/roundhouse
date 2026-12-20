use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use client_core::Hub;
use client_core::diagnostics::Requests;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, DragMoveEvent, Empty, Entity, InteractiveElement as _,
    IntoElement, MouseButton, MouseDownEvent, ParentElement as _, Pixels, Point, Render,
    StatefulInteractiveElement as _, Styled as _, Task, TestSupportExt as _, Window, WindowInsets, div, px,
};
use look::{Hand as _, Space, Tooltipped as _, Type, Typeset as _};
use parking_lot::Mutex;

use super::connection::Connection;
use super::history::{COLUMNS, Plot, SPAN};
use super::metrics::{History, Sample, Snapshot};
use super::placement::Position;
use super::popover::{self, StatsArea};
use super::route::Destination;
use super::usage::{Sampler, Usage};

const SAMPLES_PER_USAGE_READING: u64 = 10;

pub enum Location {
    Desktop,
    Phone { insets: WindowInsets, chat: bool },
}

pub fn show(window: &mut Window) {
    if window.frame_history().is_none() {
        window.set_frame_history(SPAN);
        window.refresh();
    }
}

pub(super) fn hide(window: &mut Window) {
    window.set_frame_history(Duration::ZERO);
    window.refresh();
}

pub fn toggle(window: &mut Window) {
    if window.frame_history().is_some() {
        hide(window);
    } else {
        show(window);
    }
}

#[derive(Default)]
struct Drag {
    press: Point<Pixels>,
    grip: Option<Point<Pixels>>,
}

#[derive(Default)]
struct Measurements {
    history: History,
    usage: Usage,
}

#[derive(Default)]
pub(super) struct Card {
    position: Position,
    drag: Drag,
    area: StatsArea,
    paused: Option<(Rc<Snapshot>, usize)>,
    measurements: Arc<Mutex<Measurements>>,
    hub: Option<Hub>,
    requests: Option<Requests>,
    sampling: Option<Task<()>>,
}

impl Card {
    fn follow(&mut self, hub: Option<&Hub>, cx: &mut Context<Self>) {
        let unchanged = match (self.hub.as_ref(), hub) {
            (Some(old), Some(new)) => old.same_hub(new),
            (None, None) => true,
            _ => false,
        };
        if self.sampling.is_some() && unchanged {
            return;
        }
        self.paused = None;
        self.measurements = Arc::default();
        self.hub = hub.cloned();
        self.requests = hub.map(Hub::watch_requests);
        let data = self.measurements.clone();
        let hub = self.hub.clone();
        let requests = self.requests.clone();
        let executor = cx.background_executor().clone();
        // Keep sampling through a blocked draw. One pending redraw covers both startup readings.
        let (wake, ready) = flume::bounded(1);
        let sampling = cx.background_spawn(async move {
            let mut sampler = Sampler::default();
            let mut tick = 0_u64;
            loop {
                let connection = hub.as_ref().map_or_default(Hub::network);
                let pending = requests.as_ref().map_or_default(Requests::pending);
                let sample = Sample { at: executor.now(), connection, pending };
                let usage = tick.is_multiple_of(SAMPLES_PER_USAGE_READING).then(|| sampler.sample());
                let (next, changed) = {
                    let mut data = data.lock();
                    if let Some(usage) = usage {
                        data.usage = usage;
                    }
                    data.history.push(sample)
                };
                // Rates and CPU each need two samples. After that, only path changes and their expiry wake the card.
                if tick == 1 || tick == SAMPLES_PER_USAGE_READING || changed {
                    let _ = wake.try_send(());
                }
                tick += 1;
                executor.timer(next.saturating_duration_since(executor.now())).await;
            }
        });
        self.sampling = Some(cx.spawn(async move |this, cx| {
            let _sampling = sampling;
            while ready.recv_async().await.is_ok() {
                let _ = this.update(cx, |card, cx| {
                    if card.paused.is_none() {
                        cx.notify();
                    }
                });
            }
        }));
    }

    fn dragged(&mut self, event: &DragMoveEvent<MoveCard>, window: &mut Window, cx: &mut Context<Self>) {
        let grip = *self.drag.grip.get_or_insert_with(|| self.drag.press - event.bounds.origin);
        let position = Position::dragged(event.event.position - grip, event.bounds.size, window);
        if self.position != position {
            self.position = position;
            cx.notify();
        }
    }
}

#[derive(Clone)]
pub(crate) struct View {
    pub(super) state: Entity<Card>,
    pub(super) area: StatsArea,
    pub(super) plot: Rc<Snapshot>,
    pub(super) selected: Option<usize>,
}

impl View {
    pub(crate) fn new(area: StatsArea, plot: Snapshot, selected: Option<usize>, cx: &mut App) -> Self {
        Self { area, plot: Rc::new(plot), selected, state: cx.new(|_| Card::default()) }
    }

    pub(super) fn open(&self, area: StatsArea) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let state = self.state.clone();
        move |_, _, cx| {
            state.update(cx, |card, cx| {
                card.area = area;
                cx.notify();
            });
        }
    }

    pub(super) fn select(&self, at: Option<usize>, cx: &mut App) {
        self.state.update(cx, |card, cx| {
            card.paused = at.map(|i| (self.plot.clone(), i));
            cx.notify();
        });
    }

    pub(super) fn pause(&self, cx: &mut App) {
        let index = match self.area {
            StatsArea::Connection => None,
            StatsArea::Network => self
                .plot
                .readings
                .iter()
                .enumerate()
                .max_by_key(|(_, sample)| sample.as_ref().and_then(|s| s.rtt))
                .map(|(i, _)| i),
            StatsArea::Requests => {
                self.plot.requests.iter().enumerate().max_by_key(|(_, call)| call.map(|c| c.elapsed)).map(|(i, _)| i)
            }
            StatsArea::Frames | StatsArea::Overview => self.plot.frames.slowest,
        };
        self.select(Some(index.unwrap_or(usize::from(COLUMNS) - 1)), cx);
    }
}

pub fn panel(
    target: Option<(&Hub, Destination<'_>)>,
    location: Location,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    window.frame_history()?;
    let state = window.use_state(cx, |_, _| Card::default());
    state.update(cx, |card, cx| card.follow(target.map(|(hub, _)| hub), cx));
    let card = state.read(cx);
    let (plot, selected) = if let Some((snapshot, index)) = &card.paused {
        (snapshot.clone(), Some(*index))
    } else {
        let calls = card.requests.as_ref().map_or_default(Requests::completed);
        let data = card.measurements.lock();
        let frames = Plot::new(
            window.frame_history()?,
            window.refresh_interval(cx),
            data.usage,
            window.last_frame_age().unwrap_or_default(),
        );
        (Rc::new(data.history.snapshot(frames, &calls, cx.background_executor().now())), None)
    };
    let position = card.position;
    let view = View { state: state.clone(), area: card.area, plot, selected };
    let connection = target
        .filter(|_| view.area == StatsArea::Connection)
        .map(|(_, destination)| Connection::at(destination, view.plot.reading(view.selected)));
    let body = popover::draw(&view, connection, window, cx);
    let panel = div().occlude().id("performance-stats").test_support().child(body);
    Some(match location {
        Location::Desktop => position.place(panel.on_drag_move(window.listener_for(&state, Card::dragged)), window),
        Location::Phone { insets, chat } => {
            let margin = Space::Medium.size();
            let size = window.viewport_size();
            let left = insets.safe_area.left + margin;
            let width = (size.width - left - insets.safe_area.right - margin).min(px(400.0));
            let above_keyboard = insets.safe_area.bottom.max(insets.ime.bottom);
            let room = size.height - insets.safe_area.top - above_keyboard - margin * 2.0;
            let composer = if chat { px(110.0).min((room - px(360.0)).max(px(0.0))) } else { px(0.0) };
            panel
                .absolute()
                .right(insets.safe_area.right + margin)
                .bottom(above_keyboard + margin + composer)
                .w(width)
                .max_h((room - composer).max(px(44.0)))
                .overflow_y_scroll()
                .into_any_element()
        }
    })
}

struct MoveCard;

impl Render for MoveCard {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

pub(super) fn heading(view: &View, title: &'static str, window: &Window) -> impl IntoElement {
    div()
        .id("performance-header")
        .test_support()
        .grab()
        .flex_1()
        .typeset(Type::Heading, window)
        .emphasis()
        .says("Drag to move. Double-click to return to the bottom right.", window)
        .on_mouse_down(
            MouseButton::Left,
            window.listener_for(&view.state, |card, event: &MouseDownEvent, _, _| {
                card.drag = Drag { press: event.position, grip: None };
            }),
        )
        .on_click(window.listener_for(&view.state, |card, event: &ClickEvent, _, cx| {
            if event.click_count() == 2 {
                card.position = Position::default();
                cx.notify();
            }
        }))
        .on_drag(MoveCard, |_, _, _, cx| cx.new(|_| MoveCard))
        .child(title)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::collections::VecDeque;

    use super::*;

    #[gpui_kit::test]
    fn the_card_wakes_an_idle_window_only_for_the_first_rates_and_cpu_reading(cx: &mut gpui_kit::TestAppContext) {
        let card = cx.new(|cx| {
            let mut card = Card::default();
            card.follow(None, cx);
            card
        });
        let notifications = Rc::new(Cell::new(0));
        let count = notifications.clone();
        let _subscription = cx.update(|cx| cx.observe(&card, move |_, _| count.set(count.get() + 1)));
        let usage = |cx: &gpui_kit::TestAppContext| cx.read_entity(&card, |card, _| card.measurements.lock().usage);
        cx.run_until_parked();
        assert!(usage(cx).memory_bytes.is_some_and(|bytes| bytes > 0));
        assert_eq!(usage(cx).cpu_percent, None);
        cx.executor().advance_clock(Duration::from_millis(99));
        cx.run_until_parked();
        assert_eq!(notifications.get(), 0);
        cx.executor().advance_clock(Duration::from_millis(1));
        cx.run_until_parked();
        assert_eq!(notifications.get(), 1);
        cx.executor().advance_clock(Duration::from_millis(899));
        cx.run_until_parked();
        assert_eq!(usage(cx).cpu_percent, None);
        assert_eq!(notifications.get(), 1);
        cx.executor().advance_clock(Duration::from_millis(1));
        cx.run_until_parked();
        assert!(usage(cx).cpu_percent.is_some());
        assert_eq!(notifications.get(), 2);
        cx.executor().advance_clock(Duration::from_secs(3));
        cx.run_until_parked();
        assert_eq!(notifications.get(), 2);

        let weak = card.downgrade();
        cx.update(|_| drop(card));
        cx.run_until_parked();
        assert!(weak.upgrade().is_none());
    }

    #[gpui_kit::test]
    fn pausing_before_the_first_rates_keeps_the_card_quiet_and_closing_stops_sampling(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let frames = Plot::new(&VecDeque::new(), None, Usage::default(), Duration::ZERO);
        let plot = History::default().snapshot(frames, &[], cx.executor().now());
        let view = cx.update(|cx| View::new(StatsArea::Overview, plot, None, cx));
        view.state.update(cx, |card, cx| card.follow(None, cx));
        cx.update(|cx| view.pause(cx));
        let samples = cx.read_entity(&view.state, |card, _| Arc::downgrade(&card.measurements));
        let _subscription = cx.update(|cx| cx.observe(&view.state, |_, _| panic!("redrew while paused")));

        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_millis(100));
        cx.run_until_parked();
        assert!(samples.upgrade().unwrap().lock().usage.memory_bytes.is_some());

        cx.update(|_| drop(view));
        cx.run_until_parked();
        assert!(samples.upgrade().is_none());
    }
}
