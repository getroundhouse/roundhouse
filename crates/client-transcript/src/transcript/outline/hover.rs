//! The outline borrows the chat pane. Only choosing a destination moves the transcript.

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::{App, Bounds, Context, Global, Pixels, Point, Subscription, Task, Window, px};
use look::motion::{self, ScrollingOn};

use super::Line;
use super::position::Position;
use super::ticks::{MOST_TICKS, shown};

const OPEN_DELAY: Duration = Duration::from_millis(150);
/// Enough time to cross a gap beside a short prompt on the way to a longer one.
const CLOSE_DELAY: Duration = Duration::from_millis(200);
const HOLD: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutlineClick {
    Prepare,
    Tick,
    Latest,
}

pub struct OutlineFeedback(pub Box<dyn Fn(OutlineClick)>);
impl Global for OutlineFeedback {}

fn feel(click: OutlineClick, cx: &App) {
    if let Some(feedback) = cx.try_global::<OutlineFeedback>() {
        (feedback.0)(click);
    }
}

struct Press {
    touch: bool,
    start: Pixels,
    y: Pixels,
    since: Instant,
    dragged: bool,
    was_open: bool,
    edge: ScrollingOn,
    remainder: Pixels,
}

struct Fold {
    from: f32,
    since: Instant,
}

/// Keyed to the drawn transcript, so switching chats drops even an unfinished gesture.
#[derive(Default)]
pub(super) struct Hover {
    pub pos: Position,
    pub open: bool,
    pub hits: Vec<(usize, Bounds<Pixels>)>,
    pub rail: Bounds<Pixels>,
    pane: Bounds<Pixels>,
    pub pending_scroll: Pixels,
    pub last_wheel: Option<Instant>,
    pub touch: bool,
    lines: Rc<[Line]>,
    glide: Option<(Pixels, Instant)>,
    press: Option<Press>,
    fold: Option<Fold>,
    waiting: Option<Task<()>>,
    over: bool,
    last_click: Option<Instant>,
    rail_x: Option<Pixels>,
    wheel_remainder: Pixels,
    _escape: Option<Subscription>,
    _activation: Option<Subscription>,
}

impl Hover {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let this = cx.weak_entity();
        let id = window.window_handle().window_id();
        let escape = cx.intercept_keystrokes(move |event, window, cx| {
            if event.keystroke.key == "escape" && window.window_handle().window_id() == id {
                let _ = this.update(cx, |state: &mut Self, cx| {
                    if state.open {
                        state.close(cx);
                        cx.stop_propagation();
                    }
                });
            }
        });
        let activation = cx.observe_window_activation(window, |state, window, cx| {
            if !window.is_window_active() {
                state.close(cx);
            }
        });
        Self { _escape: Some(escape), _activation: Some(activation), ..Self::default() }
    }

    fn amount(&self, cx: &App) -> f32 {
        let end = if self.open { 1.0 } else { 0.0 };
        let Some(fold) = &self.fold else { return end };
        if cx.reduce_motion() {
            return end;
        }
        let elapsed = cx.background_executor().now().saturating_duration_since(fold.since);
        fold.from + (end - fold.from) * motion::lift(elapsed.as_secs_f32() / motion::LIFT.as_secs_f32())
    }

    fn show(&mut self, open: bool, cx: &mut Context<Self>) {
        self.waiting = None;
        if self.open != open {
            self.fold = Some(Fold { from: self.amount(cx), since: cx.background_executor().now() });
            self.open = open;
            cx.notify();
        }
    }

    pub(super) fn close(&mut self, cx: &mut Context<Self>) {
        self.press = None;
        self.glide = None;
        self.over = false;
        self.rail_x = None;
        self.wheel_remainder = px(0.0);
        self.pos.latest = false;
        self.pos.pull = None;
        self.pending_scroll = px(0.0);
        self.show(false, cx);
    }

    pub(super) fn frame(
        &mut self,
        lines: &Rc<[Line]>,
        at: usize,
        pitch: Pixels,
        pane: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> f32 {
        let count = lines.len();
        let amount = self.amount(cx);
        if (self.open && amount >= 1.0) || (!self.open && amount <= 0.0) {
            self.fold = None;
        } else {
            window.request_animation_frame();
        }
        self.pane = pane;
        self.pos.pitch = pitch;
        self.pos.count = count;
        if !self.open && amount == 0.0 && self.waiting.is_none() {
            self.pos.first = shown(count, at).start;
            self.pos.focus = at;
            self.pos.anchor = at;
            self.hits.clear();
        } else if !Rc::ptr_eq(&self.lines, lines) {
            self.pos.follow(&self.lines, lines);
        }
        self.lines = lines.clone();
        self.advance(window, cx);
        self.slide(window, cx);
        amount
    }

    /// Ease the stack towards the selected prompt. Stop as soon as the pointer crosses into the prompts.
    fn slide(&mut self, window: &mut Window, cx: &App) {
        let Some((target, last)) = self.glide else { return };
        let now = cx.background_executor().now();
        let elapsed = now.saturating_duration_since(last).as_secs_f32();
        let left = (self.pos.y - target) * (-elapsed / 0.034).exp();
        if cx.reduce_motion() || left.abs() < px(0.25) {
            self.pos.y = target;
            self.glide = None;
        } else {
            self.pos.y = target + left;
            self.glide = Some((target, now));
            window.request_animation_frame();
        }
    }

    pub(super) fn pressed(&self) -> bool {
        self.press.is_some()
    }

    fn aim(&mut self, y: Pixels, touch: bool, cx: &mut Context<Self>) {
        let before = self.pos;
        self.pos.aim(y, touch, cx.reduce_motion(), self.pane.size.height);
        if self.open && self.fold.is_none() && !cx.reduce_motion() {
            let target = self.pos.y;
            if self.pos.anchor != before.anchor {
                let last = self.glide.take().map_or_else(|| cx.background_executor().now(), |(_, last)| last);
                if let Some((_, bounds)) = self.hits.iter().find(|(i, _)| *i == self.pos.anchor) {
                    self.pos.y = bounds.center().y - self.pane.center().y;
                    self.glide = Some((target, last));
                }
            } else if let Some((to, _)) = &mut self.glide {
                *to = target;
                self.pos.y = before.y;
            }
        }
        if touch {
            let now = cx.background_executor().now();
            if self.pos.latest != before.latest {
                feel(if self.pos.latest { OutlineClick::Latest } else { OutlineClick::Tick }, cx);
            } else if before.focus != self.pos.focus
                && self.last_click.is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_millis(80))
            {
                feel(OutlineClick::Tick, cx);
                self.last_click = Some(now);
            }
        }
    }

    pub(super) fn begin(&mut self, y: Pixels, touch: bool, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        self.press = Some(Press {
            touch,
            start: y,
            y,
            since: now,
            dragged: false,
            was_open: self.open,
            edge: ScrollingOn::default(),
            remainder: px(0.0),
        });
        self.touch = touch;
        self.pending_scroll = px(0.0);
        self.last_click = None;
        if touch {
            feel(OutlineClick::Prepare, cx);
        }
        self.aim(y, touch, cx);
        self.show(true, cx);
        cx.notify();
    }

    pub(super) fn drag(&mut self, y: Pixels, cx: &mut Context<Self>) {
        let Some(press) = &mut self.press else { return };
        press.y = y;
        press.dragged |= (y - press.start).abs() >= px(4.0);
        if press.dragged {
            self.aim(y, self.touch, cx);
            cx.notify();
        }
    }

    pub(super) fn release(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(press) = self.press.take() else { return false };
        let elapsed = cx.background_executor().now().saturating_duration_since(press.since);
        if !press.touch || press.was_open || press.dragged || elapsed >= HOLD {
            return true;
        }
        self.pos.pull = None;
        cx.notify();
        false
    }

    fn advance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(press) = &mut self.press else { return };
        let now = cx.background_executor().now();
        let limit = self.pos.count.saturating_sub(MOST_TICKS);
        let edge = (self.pos.half() - self.pos.pitch).max(px(0.0));
        if self.pos.latest || (press.y < -edge && self.pos.first == 0) || (press.y > edge && self.pos.first == limit) {
            press.edge = ScrollingOn::default();
            press.remainder = px(0.0);
            return;
        }
        let reach = edge + self.pos.pitch * 2.0;
        let Some(delta) = press.edge.by(press.y.clamp(-reach, reach), -edge..edge, now) else {
            press.remainder = px(0.0);
            return;
        };
        window.request_animation_frame();
        if !press.dragged && now.saturating_duration_since(press.since) < HOLD {
            return;
        }
        press.remainder += delta;
        let y = press.y;
        let before = self.pos.first;
        while press.remainder.abs() >= self.pos.pitch {
            if press.remainder < px(0.0) {
                self.pos.first = self.pos.first.saturating_sub(1);
                press.remainder += self.pos.pitch;
            } else {
                self.pos.first = (self.pos.first + 1).min(limit);
                press.remainder -= self.pos.pitch;
            }
        }
        if before != self.pos.first {
            self.aim(y, self.touch, cx);
        }
    }

    pub(super) fn wheel(&mut self, point: Point<Pixels>, delta: Pixels, cx: &mut Context<Self>) {
        if !self.open {
            self.waiting = None;
            return;
        }
        if self.pressed() {
            return;
        }
        if !self.touch && self.rail.contains(&point) {
            // Turning the wheel over a tick moves the marks past the stationary pointer.
            self.wheel_remainder -= delta;
            let steps = (self.wheel_remainder / 36.0).to_i32();
            self.wheel_remainder = px(f32::from(self.wheel_remainder) % 36.0);
            let last = self.pos.count.saturating_sub(MOST_TICKS);
            self.pos.first = self.pos.first.saturating_add_signed(isize::try_from(steps).unwrap_or_default()).min(last);
            self.aim(point.y - self.rail.center().y, false, cx);
        } else {
            self.wheel_remainder = px(0.0);
            self.glide = None;
            self.pending_scroll += delta;
        }
        cx.notify();
    }

    pub(super) fn hit(&self, point: Point<Pixels>) -> Option<usize> {
        self.hits.iter().find(|(_, b)| b.contains(&point)).map(|hit| hit.0)
    }

    fn mouse_drag(&mut self, point: Point<Pixels>, cx: &mut Context<Self>) {
        if point.x >= self.rail.left() - px(8.0) {
            self.drag(point.y - self.rail.center().y, cx);
        } else {
            if let Some(press) = &mut self.press {
                press.y = px(0.0);
            }
            if let Some(i) = self.hit(point) {
                self.pos.focus = i;
                cx.notify();
            }
        }
    }

    pub(super) fn pointer(&mut self, point: Point<Pixels>, rail: bool, cx: &mut Context<Self>) {
        let y = point.y - self.rail.center().y;
        if self.pressed() {
            if !self.touch {
                self.mouse_drag(point, cx);
            }
            return;
        }
        if self.open && self.touch {
            return;
        }
        let hit = self.open.then(|| self.hit(point)).flatten();
        let over = rail || hit.is_some();
        if !rail {
            self.glide = None;
            self.rail_x = None;
        }
        if rail {
            self.touch = false;
            // A diagonal move toward a bubble should leave it where the pointer saw it.
            let x = self.rail_x.get_or_insert(point.x);
            if self.open && point.x < *x - px(3.0) {
                self.waiting = None;
                return;
            }
            *x = point.x;
            self.aim(y, false, cx);
            if self.open {
                cx.notify();
            }
        } else if let Some(i) = hit
            && i != self.pos.focus
        {
            self.pos.focus = i;
            cx.notify();
        }
        if self.over == over && self.waiting.is_some() {
            return;
        }
        self.over = over;
        self.waiting = None;
        if over != self.open {
            let delay = if over { OPEN_DELAY } else { CLOSE_DELAY };
            self.waiting = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(delay).await;
                let _ = this.update(cx, |state, cx| {
                    if over {
                        state.show(true, cx);
                    } else {
                        state.close(cx);
                    }
                });
            }));
        }
    }
}
