use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use client_core::Hub;
use client_core::diagnostics::Requests;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, DragMoveEvent, Empty, Entity, InteractiveElement as _,
    IntoElement, MouseButton, MouseDownEvent, ParentElement as _, Pixels, Point, Render,
    StatefulInteractiveElement as _, Styled as _, Task, TestSupportExt as _, Window, WindowInsets, div, px,
};
use look::{Hand as _, Space, Tooltipped as _, Type, Typeset as _};
use parking_lot::Mutex;

use super::history::{COLUMNS, Plot, SPAN};
use super::metrics::{History, Sample, Snapshot};
use super::placement::Position;
use super::popover::{self, StatsArea};
use super::usage::{Sampler, Usage};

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
        // Keep sampling through a blocked draw, without ever asking for one.
        self.sampling = Some(cx.background_spawn(async move {
            let mut sampler = Sampler::default();
            let mut until_usage = 0;
            loop {
                let (round, network) = hub.as_ref().map_or_default(Hub::network);
                let pending = requests.as_ref().map_or_default(Requests::pending);
                let sample = Sample { at: Instant::now(), round, network, pending };
                let usage = (until_usage == 0).then(|| sampler.sample());
                until_usage = (until_usage + 1) % 10;
                {
                    let mut data = data.lock();
                    if let Some(usage) = usage {
                        data.usage = usage;
                    }
                    data.history.push(sample);
                }
                executor.timer(SPAN / u32::from(COLUMNS)).await;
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
            StatsArea::Network => self
                .plot
                .readings
                .iter()
                .enumerate()
                .max_by_key(|(_, sample)| sample.and_then(|s| s.rtt))
                .map(|(i, _)| i),
            StatsArea::Requests => {
                self.plot.requests.iter().enumerate().max_by_key(|(_, call)| call.map(|c| c.elapsed)).map(|(i, _)| i)
            }
            StatsArea::Frames | StatsArea::Overview => self.plot.frames.slowest,
        };
        self.select(Some(index.unwrap_or(usize::from(COLUMNS) - 1)), cx);
    }
}

pub fn panel(hub: Option<&Hub>, location: Location, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    window.frame_history()?;
    let state = window.use_state(cx, |_, _| Card::default());
    state.update(cx, |card, cx| card.follow(hub, cx));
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
        (Rc::new(data.history.snapshot(frames, &calls, Instant::now())), None)
    };
    let position = card.position;
    let view = View { state: state.clone(), area: card.area, plot, selected };
    let body = popover::draw(&view, window, cx);
    let panel = div().occlude().id("performance-stats").test_support().child(body);
    Some(match location {
        Location::Desktop => {
            let panel = panel.w(px(320.0)).on_drag_move(window.listener_for(&state, Card::dragged));
            position.place(panel, window)
        }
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
    use std::time::Duration;

    use super::*;

    #[gpui_kit::test]
    fn the_card_reads_memory_at_once_and_cpu_after_a_second_without_keeping_itself_alive(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let card = cx.new(|cx| {
            let mut card = Card::default();
            card.follow(None, cx);
            card
        });
        let usage = |cx: &gpui_kit::TestAppContext| cx.read_entity(&card, |card, _| card.measurements.lock().usage);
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
