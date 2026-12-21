use std::time::Duration;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{AppContext as _, Context, Entity, Pixels, Subscription, Task, Window, px};

use super::Finding;
use crate::transcript::Transcript;

/// How long finding waits after a key, so a word isn't looked for a letter at a time.
const PAUSE: Duration = Duration::from_millis(150);
/// Clear of the outline's ticks.
const RIGHT: Pixels = px(32.0);

pub(crate) struct Bar {
    input: Entity<InputState>,
    waiting: Option<Task<()>>,
    _typing: Subscription,
}

impl Bar {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Transcript>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Find in chat"));
        let typing = cx.subscribe_in(&input, window, |t, _, event: &InputEvent, window, cx| match event {
            InputEvent::Change => t.typed(cx),
            InputEvent::PressEnter { shift, .. } => t.find_next(!shift, window, cx),
            InputEvent::Focus | InputEvent::Blur => {}
        });
        Self { input, waiting: None, _typing: typing }
    }

    /// Focuses the find bar with what's in it selected, so typing replaces it.
    pub(crate) fn focus(&self, window: &mut Window, cx: &mut Context<Transcript>) {
        self.input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }

    pub(crate) fn query(&self, cx: &gpui_kit::App) -> String {
        self.input.read(cx).value().to_string()
    }
}

impl Transcript {
    fn typed(&mut self, cx: &mut Context<Self>) {
        let Some(Finding::Chat { bar, query }) = &mut self.finding else { return };
        *query = None;
        bar.waiting = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            // Unless Enter has looked for it already.
            let _ = this.update(cx, |t, cx| {
                if t.typing(cx) {
                    t.find_again(cx);
                }
            });
        }));
        self.clear_match(cx);
        cx.notify();
    }

    pub(crate) fn typing(&self, cx: &gpui_kit::App) -> bool {
        let Some(Finding::Chat { bar, query }) = &self.finding else { return false };
        query.as_ref().map_or("", |query| query.needle.query()) != bar.query(cx)
    }

    pub(crate) fn find_bar(&self, cx: &mut Context<Self>) -> Option<look::FindBar> {
        let Finding::Chat { bar, query } = self.finding.as_ref()? else { return None };
        let found = query.as_ref().map(|query| query.found());
        let bar = look::find_bar(&bar.input, found)
            .can_refresh(query.as_ref().is_some_and(|query| query.needs_refresh() || query.counting.is_some()))
            .clear_right(RIGHT)
            .on_step(cx.listener(|t, step: &look::FindStep, window, cx| {
                t.find_next(*step == look::FindStep::Next, window, cx);
            }))
            .on_close(cx.listener(|t, (): &(), _, cx| t.close_find(cx)));
        Some(bar)
    }
}
