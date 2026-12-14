//! The shortcut and the row under it compete for the same raw touches.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::TouchPhase::{Cancelled, Ended, Moved, Started};
use gpui_kit::{
    Context, DispatchPhase, GestureTuning, InteractiveElement as _, IntoElement, LongPressEvent, ParentElement as _,
    Render, Styled as _, Subscription, TestAppContext, TouchEvent, TouchId, TouchPhase, VisualTestContext, Window,
    canvas, div, point, px,
};

use super::list_row;
use crate::{Combination, RowSize};

#[derive(Debug, PartialEq, Eq)]
enum Action {
    Press(usize),
    Click,
    Shortcut,
    Scroll(TouchPhase),
    Hold(TouchPhase),
}

type Actions = Rc<RefCell<Vec<Action>>>;

struct Row(Actions);

impl Render for Row {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let pressed = self.0.clone();
        let clicked = self.0.clone();
        let scrolled = self.0.clone();
        let held = self.0.clone();
        let row = list_row("row", RowSize::Large)
            .button("Open")
            .on_press(move |event, _, _| pressed.borrow_mut().push(Action::Press(event.click_count)))
            .on_click(move |_, _, _| clicked.borrow_mut().push(Action::Click));
        div()
            .size_full()
            .on_scroll(move |event, _, _| scrolled.borrow_mut().push(Action::Scroll(event.touch_phase)))
            .child(row)
            .child(canvas(
                |_, _, _| {},
                move |_, (), window, _| {
                    window.on_mouse_event(move |event: &LongPressEvent, phase, window, _| {
                        if phase == DispatchPhase::Bubble {
                            held.borrow_mut().push(Action::Hold(event.phase));
                            window.prevent_default();
                        }
                    });
                },
            ))
    }
}

fn open(cx: &mut TestAppContext) -> (&mut VisualTestContext, Actions, Subscription) {
    cx.update(gpui_kit::init);
    cx.update(|cx| crate::apply(Combination::PHONE, cx));
    let actions = Actions::default();
    let seen = actions.clone();
    let (_, cx) = cx.add_window_view(move |window, cx| {
        Combination::give_the_apps_to(window, cx);
        Row(seen)
    });
    let fired = actions.clone();
    let shortcut = cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        window.on_multi_finger_tap(4, 2, move |_, _| fired.borrow_mut().push(Action::Shortcut))
    });
    (cx, actions, shortcut)
}

fn touch(cx: &mut VisualTestContext, id: u64, phase: TouchPhase, x: f32) {
    cx.simulate_event(TouchEvent { id: TouchId(id), phase, position: point(px(x), px(24.0)), ..Default::default() });
}

fn four(cx: &mut VisualTestContext, first: u64, phase: TouchPhase, offset: f32) {
    for (id, x) in (first..).zip([40.0, 100.0, 160.0, 220.0]) {
        touch(cx, id, phase, x + offset);
    }
}

#[gpui_kit::test]
fn the_four_finger_double_tap_waits_for_the_last_lift_and_never_presses_the_row(cx: &mut TestAppContext) {
    let (cx, actions, _shortcut) = open(cx);
    four(cx, 1, Started, 0.0);
    four(cx, 1, Ended, 1.0);
    cx.executor().advance_clock(Duration::from_millis(125));

    for (id, x) in [(5, 166.0), (6, 46.0), (7, 226.0), (8, 106.0)] {
        touch(cx, id, Started, x);
    }
    touch(cx, 6, Moved, 48.0);
    touch(cx, 8, Ended, 106.0);
    touch(cx, 5, Ended, 166.0);
    touch(cx, 6, Ended, 48.0);
    assert!(actions.borrow().is_empty());

    touch(cx, 7, Ended, 226.0);
    assert_eq!(*actions.borrow(), [Action::Shortcut]);
}

#[gpui_kit::test]
fn a_missed_shortcut_doesnt_click_or_count_towards_the_next_one(cx: &mut TestAppContext) {
    #[derive(Debug, PartialEq, Eq)]
    enum Miss {
        Three,
        Five,
        Replacement,
        Move,
        Release,
        Cancel,
        Hold,
    }
    use Miss::{Cancel, Five, Hold, Move, Release, Replacement, Three};

    for miss in [Three, Five, Replacement, Move, Release, Cancel, Hold] {
        let (cx, actions, _shortcut) = open(cx);
        four(cx, 1, Started, 0.0);
        four(cx, 1, Ended, 0.0);

        let contacts = [(5, 40.0), (6, 100.0), (7, 160.0), (8, 220.0), (9, 280.0)];
        let count = match miss {
            Three => 3,
            Five => 5,
            Replacement | Move | Release | Cancel | Hold => 4,
        };
        for &(id, x) in &contacts[..count] {
            if miss == Replacement && id == 8 {
                touch(cx, 5, Ended, 40.0);
            }
            touch(cx, id, Started, x);
        }
        match miss {
            Move => touch(cx, 7, Moved, 190.0),
            Hold => {
                cx.executor().advance_clock(GestureTuning::default().long_press_duration + Duration::from_millis(1));
            }
            Three | Five | Replacement | Release | Cancel => {}
        }
        for &(id, x) in &contacts[..count] {
            match (&miss, id) {
                (Replacement, 5) => {}
                (Release, 6) => touch(cx, id, Ended, 130.0),
                (Cancel, 7) => touch(cx, id, Cancelled, x),
                _ => touch(cx, id, Ended, x),
            }
        }

        four(cx, 10, Started, 0.0);
        four(cx, 10, Ended, 0.0);
        assert!(actions.borrow().is_empty(), "{miss:?}");
        four(cx, 14, Started, 0.0);
        four(cx, 14, Ended, 0.0);
        assert_eq!(*actions.borrow(), [Action::Shortcut], "{miss:?}");
    }
}

#[gpui_kit::test]
fn a_tap_too_late_or_too_far_away_starts_a_new_pair(cx: &mut TestAppContext) {
    let late = GestureTuning::default().multi_tap_interval + Duration::from_millis(1);
    for (after, offset) in [(late, 0.0), (Duration::ZERO, 40.0)] {
        let (cx, actions, _shortcut) = open(cx);
        four(cx, 1, Started, 0.0);
        four(cx, 1, Ended, 0.0);

        cx.executor().advance_clock(after);
        four(cx, 5, Started, offset);
        four(cx, 5, Ended, offset);
        assert!(actions.borrow().is_empty());

        four(cx, 9, Started, offset);
        four(cx, 9, Ended, offset);
        assert_eq!(*actions.borrow(), [Action::Shortcut]);
    }
}

#[gpui_kit::test]
fn one_finger_still_clicks_and_interrupts_a_shortcut(cx: &mut TestAppContext) {
    let (cx, actions, shortcut) = open(cx);
    four(cx, 1, Started, 0.0);
    four(cx, 1, Ended, 0.0);

    touch(cx, 5, Started, 40.0);
    touch(cx, 5, Ended, 40.0);
    four(cx, 6, Started, 0.0);
    four(cx, 6, Ended, 0.0);
    assert_eq!(*actions.borrow(), [Action::Press(1), Action::Click]);

    drop(shortcut);
    four(cx, 10, Started, 0.0);
    four(cx, 10, Ended, 0.0);
    assert_eq!(*actions.borrow(), [Action::Press(1), Action::Click, Action::Press(1), Action::Click]);
}

#[gpui_kit::test]
fn more_fingers_dont_steal_a_scroll_or_a_claimed_hold(cx: &mut TestAppContext) {
    let (cx, actions, _shortcut) = open(cx);
    touch(cx, 1, Started, 40.0);
    cx.executor().advance_clock(GestureTuning::default().long_press_duration + Duration::from_millis(1));
    touch(cx, 2, Started, 100.0);
    touch(cx, 2, Ended, 100.0);
    touch(cx, 1, Ended, 40.0);

    touch(cx, 3, Started, 40.0);
    touch(cx, 3, Moved, 65.0);
    touch(cx, 4, Started, 100.0);
    touch(cx, 4, Ended, 100.0);
    touch(cx, 3, Ended, 65.0);

    assert_eq!(
        *actions.borrow(),
        [Action::Hold(Started), Action::Hold(Ended), Action::Scroll(Started), Action::Scroll(Ended)]
    );
}
