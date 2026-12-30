use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{
    Context, Div, InteractiveElement as _, MouseMoveEvent, Stateful, StatefulInteractiveElement as _, Task,
};
use protocol::client::chat_lists::WorkspaceRow;
use protocol::model::WorkspaceId;

use crate::app::AppView;

/// Long enough to finish a click it was on its way to, and short enough that a pointer left resting there while
/// someone types doesn't keep the order from changing.
pub(crate) const HOLDS_FOR: Duration = Duration::from_millis(1500);

type Holder<V> = fn(&mut AppView) -> &mut Hold<V>;

/// `V` is what the list is showing, such as the order chosen, and the order holds only while that stays the same, so
/// choosing another takes at once.
pub(crate) struct Hold<V> {
    pub(super) pointing: bool,
    pub(super) moved_at: Option<Instant>,
    /// Draws the list again once the hold has run out, so the order the hold kept back shows.
    pub(super) releasing: Option<Task<()>>,
    pub(super) row_menu: Option<look::OpenMenu>,
    pub(super) shown: Option<(V, Vec<WorkspaceId>)>,
}

impl<V> Default for Hold<V> {
    fn default() -> Self {
        Self { pointing: false, moved_at: None, releasing: None, row_menu: None, shown: None }
    }
}

impl<V: PartialEq> Hold<V> {
    /// A row's menu is drawn by the kit only while its row is under where it was opened, so it would go if its row
    /// moved.
    pub(crate) fn held(&self, showing: &V, now: Instant) -> Option<&[WorkspaceId]> {
        let moving = self.pointing && self.moved_at.is_some_and(|at| now < at + HOLDS_FOR);
        let menu = self.row_menu.as_ref().is_some_and(look::OpenMenu::is_open);
        let shown = self.shown.as_ref().filter(|(shown, _)| (moving || menu) && shown == showing);
        shown.map(|(_, order)| order.as_slice())
    }

    pub(crate) fn showed(&mut self, showing: V, order: Vec<WorkspaceId>) {
        self.shown = Some((showing, order));
    }

    pub(crate) fn last_showing(&self) -> Option<&V> {
        self.shown.as_ref().map(|(showing, _)| showing)
    }
}

impl<V> Hold<V> {
    /// Takes the pointer to be off the list, so it can't be taken to be on it once it's drawn again.
    pub(crate) fn not_drawn(&mut self) {
        self.pointing = false;
    }

    pub(super) fn hold_left(&self, now: Instant) -> Option<Duration> {
        let left = self.moved_at?.checked_add(HOLDS_FOR)?.saturating_duration_since(now);
        (!left.is_zero()).then_some(left)
    }
}

pub(crate) fn hears_the_pointer<V: 'static>(
    room: Stateful<Div>,
    hold: Holder<V>,
    cx: &mut Context<AppView>,
) -> Stateful<Div> {
    room.on_hover(cx.listener(move |t, pointing: &bool, _, cx| {
        hold(t).pointing = *pointing;
        cx.notify();
    }))
    .on_mouse_move(cx.listener(move |t, _: &MouseMoveEvent, _, cx| pointer_moved(t, hold, cx)))
}

fn pointer_moved<V: 'static>(app: &mut AppView, hold: Holder<V>, cx: &mut Context<AppView>) {
    hold(app).moved_at = Some(cx.background_executor().now());
    if hold(app).releasing.is_some() {
        return;
    }
    let releasing = cx.spawn(async move |this, cx| {
        // However often it moves meanwhile.
        while let Ok(Some(left)) = this.update(cx, |t, cx| hold(t).hold_left(cx.background_executor().now())) {
            cx.background_executor().timer(left).await;
        }
        let _ = this.update(cx, |t, cx| {
            hold(t).releasing = None;
            cx.notify();
        });
    });
    hold(app).releasing = Some(releasing);
}

/// Holds the order while `menu` is open, until it's dismissed, or goes without that, as it does when its row is no
/// longer drawn.
pub(crate) fn hold_while_open<V: 'static>(
    app: &mut AppView,
    menu: &look::OpenMenu,
    hold: Holder<V>,
    cx: &mut Context<AppView>,
) {
    hold(app).row_menu = Some(menu.clone());
    let this = menu.clone();
    menu.on_close(cx, move |app, cx| {
        let open = &mut hold(app).row_menu;
        if open.as_ref().is_some_and(|open| open.is(&this)) {
            *open = None;
            cx.notify();
        }
    });
}

/// Any it doesn't name go after them, so a workspace that comes while the order holds doesn't push the others along.
pub(crate) fn keep_held(listed: &mut [usize], workspaces: &[Arc<WorkspaceRow>], held: &[WorkspaceId]) {
    let place: HashMap<&WorkspaceId, usize> = held.iter().enumerate().map(|(at, id)| (id, at)).collect();
    listed.sort_by_key(|&w| place.get(&workspaces[w].id).copied().unwrap_or(usize::MAX));
}
