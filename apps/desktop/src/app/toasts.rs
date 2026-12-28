//! A window owns placement. Each visible toast owns its clock, so pausing one leaves the others alone.

use std::time::{Duration, Instant};

use gpui_kit::component::v_flex;
use gpui_kit::{
    App, Context, ElementId, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, RenderOnce,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window, div, px,
};
use look::Space;

use super::AppView;
use crate::sides::{self, Side};
use crate::workspace_pane::Showing;

const READ_FOR: Duration = Duration::from_secs(6);

impl AppView {
    pub(super) fn toast_stack(&self, window: &Window, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let notices = self.archive_failures.toasts(cx);
        if notices.is_empty() {
            return None;
        }
        let mut bottom = Space::Large.size();
        if !self.settings_open()
            && !self.home_drawn()
            && self.archived.is_none()
            && self.pane_to_draw().is_some_and(|pane| pane.read(cx).showing() == Showing::Chat)
        {
            let right = Side::Right.shown(cx).unwrap_or_default();
            bottom = inset(sides::between(window, cx), right);
        }
        Some(v_flex().absolute().right(Space::Large).bottom(bottom).gap(Space::Small).children(notices))
    }
}

fn inset(chat: Pixels, right: Pixels) -> Pixels {
    let beside = ((chat - client_transcript::COMPOSER_WIDTH) / 2.0).max(Space::Large.size());
    if right + beside < look::Toast::WIDTH + Space::Large.size() + Space::Small.size() {
        // Include the composer’s bottom margin, control row and clearance above it.
        px(72.0)
    } else {
        Space::Large.size()
    }
}

#[derive(IntoElement)]
pub(super) struct Timed {
    id: ElementId,
    toast: look::Toast,
    close: Box<dyn Fn(&mut App)>,
}

impl Timed {
    pub(super) fn new(id: ElementId, toast: look::Toast, close: impl Fn(&mut App) + 'static) -> Self {
        Self { id, toast, close: Box::new(close) }
    }
}

impl RenderOnce for Timed {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let clock = window.use_keyed_state(self.id.clone(), cx, |window, cx| Clock::start(self.close, window, cx));
        let focus = clock.read(cx).focus.clone();
        let hover = clock.clone();
        let toast = self.toast.on_dismiss(move |_, _, cx| clock.update(cx, Clock::close));
        div()
            .id(self.id)
            .occlude()
            .track_focus(&focus)
            .on_hover(move |over, _, cx| {
                hover.update(cx, |clock, cx| {
                    clock.hovered = *over;
                    clock.update_timer(cx);
                });
            })
            .child(toast)
    }
}

struct Clock {
    focus: FocusHandle,
    _watch: [Subscription; 2],
    hovered: bool,
    focused: bool,
    remaining: Duration,
    running: Option<(Instant, Task<()>)>,
    close: Box<dyn Fn(&mut App)>,
}

impl Clock {
    fn start(close: Box<dyn Fn(&mut App)>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        let enter = cx.on_focus_in(&focus, window, |clock, _, cx| {
            clock.focused = true;
            clock.update_timer(cx);
        });
        let leave = cx.on_focus_out(&focus, window, |clock, _, _, cx| {
            clock.focused = false;
            clock.update_timer(cx);
        });
        let mut clock = Self {
            focus,
            _watch: [enter, leave],
            hovered: false,
            focused: false,
            remaining: READ_FOR,
            running: None,
            close,
        };
        clock.update_timer(cx);
        clock
    }

    fn update_timer(&mut self, cx: &mut Context<Self>) {
        let executor = cx.background_executor();
        if self.hovered || self.focused {
            if let Some((start, _)) = self.running.take() {
                self.remaining = self.remaining.saturating_sub(executor.now().duration_since(start));
            }
        } else if self.running.is_none() {
            let now = executor.now();
            let timer = executor.timer(self.remaining);
            let task = cx.spawn(async move |this, cx| {
                timer.await;
                let _ = this.update(cx, Self::close);
            });
            self.running = Some((now, task));
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.running = None;
        (self.close)(cx);
    }
}
