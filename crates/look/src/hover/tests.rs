use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::{
    Anchor, AppContext as _, Context, DismissEvent, Entity, EventEmitter, InteractiveElement as _, IntoElement,
    Modifiers, ParentElement as _, Render, Role, Styled as _, TestAppContext, VisualTestContext, Window, div, point,
    px, size,
};

use super::{HoldOpen, HoverCard};
use crate::{Combination, Input, Reach, Space};

pub(super) const OPENS: Duration = Duration::from_millis(100);
pub(super) const CLOSES: Duration = Duration::from_millis(50);

/// 200 px in from the window's corner, so the pointer can be off it on every side. It keeps the card's hold, as a menu
/// opened from the card would.
struct Harness {
    hold: Rc<RefCell<Option<HoldOpen>>>,
    changes: Rc<RefCell<Vec<bool>>>,
    focuses: bool,
}

impl Render for Harness {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (kept, changes) = (self.hold.clone(), self.changes.clone());
        let card = HoverCard::new("card", OPENS, CLOSES)
            .anchor(Anchor::TopLeft)
            .on_open_change(move |open, _, _| changes.borrow_mut().push(*open))
            .trigger(div().debug_selector(|| "trigger".into()).size(px(20.0)))
            .content(move |hold, _, _| {
                *kept.borrow_mut() = Some(hold.clone());
                div().debug_selector(|| "card".into()).size(px(10.0))
            });
        let card = if self.focuses { card.on_focus(Role::Group, "Square", "A card") } else { card };
        div().p(px(200.0)).child(card)
    }
}

struct Menu;

impl EventEmitter<DismissEvent> for Menu {}

type Kept<T> = Rc<RefCell<T>>;

fn harness(cx: &mut TestAppContext) -> (&mut VisualTestContext, Kept<Option<HoldOpen>>, Kept<Vec<bool>>) {
    harness_that(cx, false, Input::Pointer)
}

fn harness_that(
    cx: &mut TestAppContext,
    focuses: bool,
    input: Input,
) -> (&mut VisualTestContext, Kept<Option<HoldOpen>>, Kept<Vec<bool>>) {
    let (hold, changes) = (Rc::default(), Rc::default());
    let made = Harness { hold: Rc::clone(&hold), changes: Rc::clone(&changes), focuses };
    let (_, cx) = cx.add_window_view(move |window, _| {
        Combination { reach: Reach::Desk, input }.give_to(window);
        made
    });
    cx.update(|window, cx| {
        // In front, since the focus is only said to come or go in the window in front.
        if focuses {
            window.activate_window();
        }
        window.draw(cx).clear(cx);
    });
    (cx, hold, changes)
}

/// Moves the focus to the next of Tab's stops after a key, which tells the window the keyboard is in use.
pub(super) fn tab(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("a");
    cx.update(Window::focus_next);
    settle(cx, Duration::ZERO);
}

pub(super) fn settle(cx: &mut VisualTestContext, after: Duration) {
    cx.executor().advance_clock(after);
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        window.draw(cx).clear(cx);
    });
}

pub(super) fn move_to(cx: &mut VisualTestContext, x: f32, y: f32, after: Duration) {
    cx.simulate_mouse_move(point(px(x), px(y)), None, Modifiers::default());
    settle(cx, after);
}

pub(super) fn showing(cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds("card").is_some()
}

fn held_open(cx: &mut VisualTestContext, hold: &Kept<Option<HoldOpen>>) -> Entity<Menu> {
    move_to(cx, 210.0, 210.0, OPENS);
    let hold = hold.borrow().clone().expect("the card was drawn, with its hold");
    let menu = cx.update(|_, cx| cx.new(|_| Menu));
    cx.update(|window, cx| hold.while_open(&menu, window, cx));
    menu
}

fn dismiss(cx: &mut VisualTestContext, menu: &Entity<Menu>) {
    cx.update(|_, cx| menu.update(cx, |_, cx| cx.emit(DismissEvent)));
}

#[gpui_kit::test]
fn a_card_shows_once_the_pointer_has_rested_on_its_trigger_and_goes_once_it_has_left_both(cx: &mut TestAppContext) {
    let (cx, _, changes) = harness(cx);

    move_to(cx, 210.0, 210.0, OPENS / 2);
    assert!(!showing(cx), "not before it has rested");
    move_to(cx, 211.0, 211.0, OPENS);
    assert!(showing(cx));
    let card = cx.debug_bounds("card").unwrap().center();
    move_to(cx, card.x.as_f32(), card.y.as_f32(), CLOSES * 2);
    assert!(showing(cx), "the pointer crossed to the card");
    move_to(cx, 210.0, 210.0, OPENS);
    assert!(showing(cx), "and back");
    move_to(cx, 5.0, 5.0, CLOSES);

    assert!(!showing(cx));
    assert_eq!(*changes.borrow(), [true, false], "it said it opened once, though the pointer came back to the trigger");
}

#[gpui_kit::test]
fn a_card_whose_pointer_left_before_its_delay_doesnt_show(cx: &mut TestAppContext) {
    let (cx, _, changes) = harness(cx);

    move_to(cx, 210.0, 210.0, OPENS / 2);
    move_to(cx, 5.0, 5.0, OPENS * 4);

    assert!(!showing(cx));
    assert!(changes.borrow().is_empty());
}

#[gpui_kit::test]
fn a_card_held_open_by_a_menu_stays_wherever_the_pointer_goes_until_the_menu_is_dismissed(cx: &mut TestAppContext) {
    let (cx, hold, changes) = harness(cx);
    let menu = held_open(cx, &hold);

    move_to(cx, 5.0, 5.0, CLOSES * 4);
    let stayed = showing(cx);
    dismiss(cx, &menu);
    settle(cx, CLOSES);

    assert!(stayed, "held, though the pointer left both");
    assert!(!showing(cx), "and gone once the menu was, with the pointer on neither");
    assert_eq!(*changes.borrow(), [true, false]);
}

#[gpui_kit::test]
fn a_card_held_open_by_a_menu_that_goes_without_being_dismissed_goes_too(cx: &mut TestAppContext) {
    let (cx, hold, _) = harness(cx);
    let menu = held_open(cx, &hold);
    move_to(cx, 5.0, 5.0, CLOSES * 4);
    let stayed = showing(cx);

    drop(menu);
    cx.update(|_, _| {});
    settle(cx, CLOSES);

    assert!(stayed);
    assert!(!showing(cx));
}

#[gpui_kit::test]
fn a_card_stays_while_anything_holds_it(cx: &mut TestAppContext) {
    let (cx, hold, _) = harness(cx);
    let first = held_open(cx, &hold);
    let second = cx.update(|_, cx| cx.new(|_| Menu));
    let hold = hold.borrow().clone().unwrap();
    cx.update(|window, cx| hold.while_open(&second, window, cx));
    move_to(cx, 5.0, 5.0, CLOSES * 4);

    // As a menu is, dismissed, then dropped a frame later, which has to let go of nothing the other holds.
    dismiss(cx, &first);
    drop(first);
    cx.update(|_, _| {});
    settle(cx, CLOSES * 4);
    let still_held = showing(cx);
    dismiss(cx, &second);
    settle(cx, CLOSES);

    assert!(still_held, "the second menu still held it");
    assert!(!showing(cx));
}

#[gpui_kit::test]
fn a_card_let_go_of_with_the_pointer_on_it_or_what_its_for_stays(cx: &mut TestAppContext) {
    let (cx, hold, _) = harness(cx);
    let menu = held_open(cx, &hold);
    let card = cx.debug_bounds("card").unwrap().center();
    move_to(cx, card.x.as_f32(), card.y.as_f32(), CLOSES);
    dismiss(cx, &menu);
    settle(cx, CLOSES * 4);
    let stayed_on_the_card = showing(cx);

    let menu = held_open(cx, &hold);
    dismiss(cx, &menu);
    settle(cx, CLOSES * 4);

    assert!(stayed_on_the_card);
    assert!(showing(cx), "on what it's for");
}

#[gpui_kit::test]
fn a_hold_kept_after_its_card_closed_doesnt_hold_it_once_it_opens_again(cx: &mut TestAppContext) {
    let (cx, hold, _) = harness(cx);
    move_to(cx, 210.0, 210.0, OPENS);
    let kept = hold.borrow().clone().unwrap();
    move_to(cx, 5.0, 5.0, CLOSES);
    let menu = cx.update(|_, cx| cx.new(|_| Menu));
    cx.update(|window, cx| kept.while_open(&menu, window, cx));
    move_to(cx, 210.0, 210.0, OPENS);
    let opened_again = showing(cx);

    cx.update(|window, cx| kept.while_open(&menu, window, cx));
    move_to(cx, 5.0, 5.0, CLOSES * 4);

    assert!(opened_again);
    assert!(!showing(cx));
}

#[gpui_kit::test]
fn a_card_that_shows_on_focus_shows_at_once_as_the_keyboard_moves_the_focus_there_and_goes_as_it_moves_off(
    cx: &mut TestAppContext,
) {
    let (cx, _, changes) = harness_that(cx, true, Input::Pointer);

    tab(cx);
    let shown = showing(cx);
    settle(cx, CLOSES * 4);
    let stayed = showing(cx);
    cx.update(Window::blur);
    settle(cx, CLOSES);

    assert!(shown, "with no wait, though the pointer is nowhere near");
    assert!(stayed, "for as long as the focus is there");
    assert!(!showing(cx));
    assert_eq!(*changes.borrow(), [true, false]);
}

#[gpui_kit::test]
fn a_card_whose_trigger_a_click_focused_shows_and_goes_by_the_pointer(cx: &mut TestAppContext) {
    let (cx, _, _) = harness_that(cx, true, Input::Pointer);

    cx.simulate_click(point(px(210.0), px(210.0)), Modifiers::default());
    settle(cx, OPENS / 2);
    let at_once = showing(cx);
    settle(cx, OPENS);
    let once_rested = showing(cx);
    move_to(cx, 5.0, 5.0, CLOSES);

    assert!(!at_once, "not before the pointer has rested");
    assert!(once_rested);
    assert!(!showing(cx), "gone with the pointer, though the focus stayed");
}

struct Placed {
    anchor: Anchor,
    top: f32,
    height: f32,
}

impl Render for Placed {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let height = self.height;
        let card = HoverCard::new("card", OPENS, CLOSES)
            .anchor(self.anchor)
            .trigger(div().debug_selector(|| "trigger".into()).size(px(20.0)))
            .content(move |_, _, _| div().debug_selector(|| "card".into()).w(px(160.0)).h(px(height)));
        div().size_full().flex().flex_col().items_start().pt(px(self.top)).pl(px(200.0)).child(card)
    }
}

#[gpui_kit::test]
fn a_card_keeps_its_side_until_the_card_and_gap_no_longer_fit(cx: &mut TestAppContext) {
    for (anchor, top, height, below) in [
        (Anchor::TopLeft, 270.0, 98.0, true),
        (Anchor::TopLeft, 270.0, 99.0, false),
        (Anchor::TopLeft, 270.0, 200.0, false),
        (Anchor::BottomRight, 60.0, 40.0, false),
        (Anchor::BottomRight, 60.0, 100.0, true),
    ] {
        let (_, cx) = cx.add_window_view(move |window, _| {
            Combination::COMPUTER.give_to(window);
            Placed { anchor, top, height }
        });
        cx.simulate_resize(size(px(500.0), px(400.0)));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let trigger = cx.debug_bounds("trigger").unwrap();

        move_to(cx, trigger.center().x.as_f32(), trigger.center().y.as_f32(), OPENS);

        let card = cx.debug_bounds("card").expect("the card shows");
        let gap = if below { card.top() - trigger.bottom() } else { trigger.top() - card.bottom() };
        assert_eq!(gap, Space::XSmall.size(), "{anchor:?} at {trigger:?} placed {card:?}");
        if anchor == Anchor::TopLeft {
            assert_eq!(card.left(), trigger.left());
        } else {
            assert_eq!(card.right(), trigger.right());
        }
    }
}

struct SingleLineTrigger;

impl Render for SingleLineTrigger {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let card = HoverCard::new("card", OPENS, CLOSES).trigger(div().size(px(20.0))).content(|_, _, _| {
            div()
                .debug_selector(|| "card".into())
                .w(px(120.0))
                .line_height(px(18.0))
                .child("Show the latest checks for each workspace in the sidebar")
        });
        div().p(px(200.0)).whitespace_nowrap().child(card)
    }
}

#[gpui_kit::test]
fn a_card_wraps_its_text_even_on_a_single_line_trigger(cx: &mut TestAppContext) {
    let (_, cx) = cx.add_window_view(|window, _| {
        Combination::COMPUTER.give_to(window);
        SingleLineTrigger
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));

    move_to(cx, 210.0, 210.0, OPENS);

    let card = cx.debug_bounds("card").expect("the card shows");
    assert!(card.size.height > px(18.0), "the text should wrap within the card at {card:?}");
}

#[gpui_kit::test]
fn a_card_shows_on_focus_only_when_asked_to(cx: &mut TestAppContext) {
    let (cx, _, _) = harness(cx);
    cx.update(|window, _| window.activate_window());

    tab(cx);

    assert!(!showing(cx), "what it's for isn't one of Tab's stops");
}

#[gpui_kit::test]
fn under_touch_a_tap_shows_a_card_and_a_tap_anywhere_but_the_card_puts_it_away(cx: &mut TestAppContext) {
    let (cx, _, changes) = harness_that(cx, false, Input::Touch);

    move_to(cx, 210.0, 210.0, OPENS * 4);
    assert!(!showing(cx), "resting doesn't show it under touch");
    cx.simulate_click(point(px(210.0), px(210.0)), Modifiers::default());
    settle(cx, Duration::ZERO);
    assert!(showing(cx), "a tap on what it's for does");
    let card = cx.debug_bounds("card").unwrap().center();
    cx.simulate_click(card, Modifiers::default());
    settle(cx, CLOSES * 2);
    assert!(showing(cx), "a tap on the card leaves it");
    cx.simulate_click(point(px(5.0), px(5.0)), Modifiers::default());
    settle(cx, Duration::ZERO);
    assert!(!showing(cx), "a tap elsewhere puts it away");
    cx.simulate_click(point(px(210.0), px(210.0)), Modifiers::default());
    settle(cx, Duration::ZERO);
    cx.simulate_click(point(px(210.0), px(210.0)), Modifiers::default());
    settle(cx, Duration::ZERO);

    assert!(!showing(cx), "a second tap on what it's for puts it away");
    assert_eq!(*changes.borrow(), [true, false, true, false]);
}
