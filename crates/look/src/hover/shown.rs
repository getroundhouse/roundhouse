use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::{
    App, Bounds, Context, DismissEvent, Entity, EntityId, EventEmitter, FocusHandle, KeyDownEvent, Pixels, Point,
    Subscription, Task, WeakEntity, WeakFocusHandle, Window,
};

use super::card::OpenChange;

/// It's for the time the card was open when it was handed out, so one kept after the card has closed does nothing, even
/// once the card opens again.
#[derive(Clone)]
pub struct HoldOpen {
    pub(super) shown: WeakEntity<Shown>,
    pub(super) opening: usize,
}

impl HoldOpen {
    /// Once nothing holds the card, it goes as it would have, unless the pointer is on the card or what it's for.
    pub fn while_open<V: EventEmitter<DismissEvent>>(&self, view: &Entity<V>, window: &Window, cx: &mut App) {
        // Gone once the card's trigger is no longer drawn, when there's no card left to hold.
        let Some(shown) = self.shown.upgrade() else { return };
        let (opening, id) = (self.opening, view.entity_id());
        shown.update(cx, |shown, cx| {
            if !shown.open || shown.opening != opening {
                return;
            }
            shown.holders.push(id);
            cx.subscribe_in(view, window, move |shown, _, _: &DismissEvent, window, cx| shown.let_go(id, window, cx))
                .detach();
            cx.observe_release_in(view, window, move |shown, _, window, cx| shown.let_go(id, window, cx)).detach();
        });
    }

    pub fn while_menu_open(&self, menu: &crate::OpenMenu, window: &Window, cx: &mut App) {
        if let Some(menu) = menu.kit() {
            self.while_open(&menu, window, cx);
        }
    }
}

#[derive(Default)]
pub(super) struct Shown {
    pub(super) open: bool,
    pub(super) open_delay: Duration,
    pub(super) close_delay: Duration,
    pub(super) on_open_change: Option<OpenChange>,
    /// A newer one replaces it, and dropping it cancels it.
    pub(super) timer: Option<Task<()>>,
    on: On,
    pub(super) focus: Option<(Focus, [Subscription; 4])>,
    /// A press on the trigger stays with it, even when a press elsewhere dismisses the card.
    pub(super) trigger_at: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// It only closes once nothing does.
    pub(super) holders: Vec<EntityId>,
    /// How many times the card has opened, so a hold handed out an earlier time does nothing.
    pub(super) opening: usize,
}

#[derive(Clone)]
pub(super) struct Focus {
    pub(super) trigger: FocusHandle,
    pub(super) card: FocusHandle,
}

#[derive(Clone, Copy, Default)]
struct On {
    trigger: bool,
    card: bool,
    focus: Option<Focused>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Focused {
    Trigger,
    InCard,
}

impl Shown {
    pub(super) fn after(&mut self, delay: Duration, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.timer = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update_in(cx, |shown, window, cx| {
                if open || !shown.stays() {
                    shown.set_open(open, window, cx);
                }
            });
        }));
    }

    pub(super) fn stays(&self) -> bool {
        let On { trigger, card, focus } = self.on;
        trigger || card || focus.is_some() || !self.holders.is_empty()
    }

    pub(super) fn close_unless_kept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.stays() {
            self.after(self.close_delay, false, window, cx);
        }
    }

    pub(super) fn set_open(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.open == open {
            return;
        }
        self.open = open;
        if open {
            self.opening += 1;
        }
        cx.notify();
        // From here rather than from the element, since a timer outlives the element that set it.
        if let Some(changed) = self.on_open_change.clone() {
            changed(&open, window, cx);
        }
    }

    pub(super) fn on_trigger(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.on.trigger = on;
        if on {
            self.after(self.open_delay, true, window, cx);
        } else {
            self.close_unless_kept(window, cx);
        }
    }

    pub(super) fn tapped(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.timer = None;
        let open = !self.open;
        self.set_open(open, window, cx);
    }

    pub(super) fn escape(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" && self.open && self.holders.is_empty() {
            cx.stop_propagation();
            self.dismiss(window, cx);
        }
    }

    pub(super) fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.timer = None;
        self.on.card = false;
        // Return focus to the title before its buttons disappear. Escape's focus event belongs to this dismissal.
        if let Some((focus, _)) = &self.focus
            && focus.card.contains_focused(window, cx)
        {
            self.on.focus = window.last_input_was_keyboard().then_some(Focused::Trigger);
            window.focus(&focus.trigger, cx);
        }
        self.set_open(false, window, cx);
    }

    /// Closes the card for a press off it, unless the press is on what it's for, whose own tap does that.
    pub(super) fn pressed_off_the_card(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let on_trigger = self.trigger_at.get().is_some_and(|trigger| trigger.contains(&at));
        if !on_trigger && self.holders.is_empty() {
            self.dismiss(window, cx);
        }
    }

    pub(super) fn on_card(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.on.card = on;
        if on {
            self.timer = None;
        } else {
            self.close_unless_kept(window, cx);
        }
    }

    pub(super) fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Focus {
        if let Some((focus, _)) = &self.focus {
            return focus.clone();
        }
        let focus = Focus { trigger: cx.focus_handle().tab_stop(true), card: cx.focus_handle() };
        // Only from the keyboard. A click comes from the pointer, which shows it once it has rested.
        let came = cx.on_focus_in(&focus.trigger, window, |shown, window, cx| {
            if window.last_input_was_keyboard() && shown.on.focus != Some(Focused::Trigger) {
                shown.focused(window, cx);
            }
        });
        let went = cx.on_focus_out(&focus.trigger, window, |shown, _, window, cx| {
            shown.focus_left(Focused::Trigger, window, cx);
        });
        let came_in = cx.on_focus_in(&focus.card, window, |shown, _, _| shown.on.focus = Some(Focused::InCard));
        let went_out = cx.on_focus_out(&focus.card, window, |shown, left, window, cx| {
            shown.focus_left_card(&left.blurred, window, cx);
        });
        self.focus = Some((focus.clone(), [came, went, came_in, went_out]));
        focus
    }

    /// Past the card's last stop, to what comes after what it's for.
    pub(super) fn tab_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((Focus { trigger, card }, _)) = &self.focus else { return };
        if trigger.is_focused(window) {
            window.focus(card, cx);
        }
        window.focus_next(cx);
        if !card.contains_focused(window, cx) {
            window.focus(trigger, cx);
            window.focus_next(cx);
        }
    }

    /// Moves the focus back a stop, and from the card's first to what it's for.
    pub(super) fn tab_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((Focus { trigger, card }, _)) = &self.focus else { return };
        window.focus_prev(cx);
        if !card.contains_focused(window, cx) {
            window.focus(trigger, cx);
        }
    }

    /// If `left` still has it, it's no longer drawn, or the window is no longer in front, so the focus goes to what the
    /// card is for.
    fn focus_left_card(&mut self, left: &WeakFocusHandle, window: &mut Window, cx: &mut Context<Self>) {
        let went_with_it = window.focused(cx).is_none_or(|now| *left == now);
        if let Some((focus, _)) = self.focus.as_ref().filter(|_| went_with_it && self.open) {
            window.focus(&focus.trigger, cx);
        }
        self.focus_left(Focused::InCard, window, cx);
    }

    fn focused(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.on.focus = Some(Focused::Trigger);
        self.timer = None;
        self.set_open(true, window, cx);
    }

    /// It can be on the other already, since either is said first.
    fn focus_left(&mut self, left: Focused, window: &mut Window, cx: &mut Context<Self>) {
        self.on.focus.take_if(|focus| *focus == left);
        self.close_unless_kept(window, cx);
    }

    pub(super) fn let_go(&mut self, holder: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        let held = self.holders.len();
        self.holders.retain(|id| *id != holder);
        if self.holders.len() < held {
            self.close_unless_kept(window, cx);
        }
    }
}
