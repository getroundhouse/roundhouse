use std::time::{Duration, Instant};

use gpui_kit::{App, Global};

use super::position::Position;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutlineClick {
    Prepare,
    Tick,
    Latest,
}

pub struct OutlineFeedback(pub Box<dyn Fn(OutlineClick)>);
impl Global for OutlineFeedback {}

pub(super) fn feel(click: OutlineClick, cx: &App) {
    if let Some(feedback) = cx.try_global::<OutlineFeedback>() {
        (feedback.0)(click);
    }
}

#[derive(Default)]
pub(super) struct Feedback {
    last_click: Option<Instant>,
}

impl Feedback {
    pub(super) fn moved(&mut self, before: Position, after: Position, cx: &App) {
        let now = cx.background_executor().now();
        if after.latest != before.latest {
            feel(if after.latest { OutlineClick::Latest } else { OutlineClick::Tick }, cx);
        } else if before.focus != after.focus
            && self.last_click.is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_millis(80))
        {
            feel(OutlineClick::Tick, cx);
            self.last_click = Some(now);
        }
    }
}
