//! A window owns placement. Each visible toast owns its clock, so pausing one leaves the others alone.

use std::time::{Duration, Instant};

use gpui_kit::component::v_flex;
use gpui_kit::{
    App, Context, ElementId, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, RenderOnce,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window, div, px,
};
use look::{Space, ToastKind};
use protocol::model::WorkspaceId;

use super::AppView;
use crate::sides::{self, Side};
use crate::workspace_pane::Showing;

const READ_FOR: Duration = Duration::from_secs(6);

const VISIBLE: usize = 2;

#[derive(PartialEq)]
pub(super) enum Notice {
    Error(String),
    Archive(WorkspaceId),
    Comment { workspace: WorkspaceId, attempt: u64 },
}

#[derive(Default)]
pub(super) struct Notices {
    next: u64,
    pending: Vec<(u64, Notice)>,
}

impl Notices {
    pub(super) fn push(&mut self, notice: Notice) {
        if self.pending.iter().any(|(_, pending)| *pending == notice) {
            return;
        }
        self.next += 1;
        self.pending.push((self.next, notice));
    }

    pub(super) fn clear_comment(&mut self, id: &WorkspaceId) {
        self.pending.retain(|(_, notice)| !matches!(notice, Notice::Comment { workspace, .. } if workspace == id));
    }

    pub(super) fn clear_archive(&mut self, id: &WorkspaceId) {
        self.pending.retain(|(_, notice)| !matches!(notice, Notice::Archive(key) if key == id));
    }
}

impl AppView {
    #[cfg(any(test, feature = "testing"))]
    pub fn latest_error(&self) -> Option<&str> {
        self.notices.pending.iter().rev().find_map(|(_, notice)| match notice {
            Notice::Error(message) => Some(message.as_str()),
            Notice::Archive(_) | Notice::Comment { .. } => None,
        })
    }

    pub(super) fn comment_changed(&mut self, id: &WorkspaceId, away: bool, cx: &mut Context<Self>) {
        self.notices.clear_comment(id);
        if away && let Some(recovery) = self.panes.get(id).and_then(|pane| pane.read(cx).comment_recovery(cx)) {
            self.notices.push(Notice::Comment { workspace: id.clone(), attempt: recovery.attempt });
        }
        cx.notify();
    }

    fn comment_toast(&self, id: &WorkspaceId, attempt: u64, cx: &Context<Self>) -> Option<look::Toast> {
        let recovery = self.panes.get(id)?.read(cx).comment_recovery_for(attempt, cx)?;
        let at = &recovery.draft.position;
        let file = at.path.rsplit('/').next().unwrap_or(&at.path);
        let detail = format!("{file} · {}", at.label());
        let app = cx.weak_entity();
        let workspace = id.clone();
        let show =
            look::button("show-comment-toast", look::ButtonKind::Outlined, look::ControlSize::Small, "Show comment")
                .on_click(move |_, window, cx| {
                    let _ = app.update(cx, |app, cx| app.return_to_comment(&workspace, attempt, window, cx));
                });
        Some(
            look::toast(format!("comment-toast-{id}"), ToastKind::Warning, format!("{}.", recovery.title))
                .detail(detail)
                .action(show),
        )
    }

    // Only visible notices get a clock. The sequence keeps each clock with its notice as the stack moves.
    fn visible_toasts(&self, cx: &Context<Self>) -> Vec<Timed> {
        self.notices
            .pending
            .iter()
            .take(VISIBLE)
            .rev()
            .filter_map(|(key, notice)| {
                let key = *key;
                let toast = match notice {
                    Notice::Error(message) => {
                        look::toast(format!("error-toast-{key}"), ToastKind::Error, message.clone())
                    }
                    Notice::Archive(id) => self.archive_failures.toast(id)?,
                    Notice::Comment { workspace, attempt } => self.comment_toast(workspace, *attempt, cx)?,
                };
                let app = cx.weak_entity();
                Some(Timed::new(ElementId::Name(format!("notice-{key}").into()), toast, move |cx| {
                    let _ = app.update(cx, |app, cx| {
                        app.notices.pending.retain(|(id, _)| *id != key);
                        cx.notify();
                    });
                }))
            })
            .collect()
    }

    pub(super) fn toast_stack(&self, window: &Window, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let notices = self.visible_toasts(cx);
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
struct Timed {
    id: ElementId,
    toast: look::Toast,
    close: Box<dyn Fn(&mut App)>,
}

impl Timed {
    fn new(id: ElementId, toast: look::Toast, close: impl Fn(&mut App) + 'static) -> Self {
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
