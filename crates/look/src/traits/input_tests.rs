use std::time::Duration;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    Context, ElementId, InteractiveElement as _, IntoElement, Modifiers, ParentElement as _, Pixels, Render,
    Styled as _, TestAppContext, TestSupportExt as _, VisualTestContext, Window, deferred, div, px,
};

use super::{Combination, DrawnFor as _, Input, Reach};
use crate::bars::{BarKind, bar};
use crate::heights::BarSize;
use crate::keys::{KeyKind, key};
use crate::tooltips::Tooltipped as _;

const PARTS: [&str; 3] = ["the window's", "touch's", "a phone's"];

fn id(part: &str, what: &str) -> ElementId {
    ElementId::Name(format!("{part}: {what}").into())
}

/// A key, the same drawn late, what says something while the pointer rests on it, and a bar.
fn part(name: &'static str, window: &Window) -> impl IntoElement + use<> {
    let a_key = |what| div().id(id(name, what)).test_support().child(key(KeyKind::Capped, "cmd-k"));
    div()
        .w(px(200.0))
        .child(a_key("key"))
        .child(deferred(a_key("key drawn late")))
        .child(div().id(id(name, "says")).test_support().size(px(20.0)).says(name, window))
        .child(bar(BarKind::Words, BarSize::Regular).id(id(name, "bar")))
}

/// A computer's window, with a part drawn for touch and one drawn for a phone.
struct ThreeParts;

impl Render for ThreeParts {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .child(part(PARTS[0], window))
            .child(Input::Touch.around(|window, _| part(PARTS[1], window)))
            .child(Combination::PHONE.around(|window, _| part(PARTS[2], window)))
    }
}

fn open(cx: &mut TestAppContext) -> &mut VisualTestContext {
    cx.update(gpui_kit::init);
    cx.update(|cx| crate::theme::apply(Combination::COMPUTER, cx));
    let (_, cx) = cx.add_window_view(|window, cx| {
        Combination::give_the_apps_to(window, cx);
        ThreeParts
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx
}

fn height(cx: &mut VisualTestContext, part: &str, what: &str) -> Pixels {
    cx.update(|window, _| window.find(id(part, what)).bounds().size.height)
}

/// What the tooltip says once the pointer has rested on `part`'s, if one shows.
fn rest_on(cx: &mut VisualTestContext, part: &str) -> Option<String> {
    let over = cx.update(|window, _| window.find(id(part, "says")).bounds().center());
    cx.simulate_mouse_move(over, None, Modifiers::default());
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        window.try_find("tooltip-words").and_then(|tip| tip.label().map(str::to_string))
    })
}

#[gpui_kit::test]
fn a_key_is_left_out_of_a_part_drawn_for_touch_and_of_what_it_draws_late(cx: &mut TestAppContext) {
    let cx = open(cx);

    let drawn = PARTS.map(|part| ["key", "key drawn late"].map(|what| height(cx, part, what) > px(0.0)));

    assert_eq!(drawn, [[true, true], [false, false], [false, false]], "{PARTS:?}");
}

#[gpui_kit::test]
fn a_part_drawn_for_touch_says_nothing_while_the_pointer_rests_on_it(cx: &mut TestAppContext) {
    let cx = open(cx);

    let said = PARTS.map(|part| rest_on(cx, part));

    assert_eq!(said, [Some(PARTS[0].to_string()), None, None]);
}

#[gpui_kit::test]
fn a_part_drawn_for_touch_keeps_the_windows_reach_and_one_drawn_for_a_phone_takes_a_handhelds(cx: &mut TestAppContext) {
    let cx = open(cx);
    let (desk, handheld) = (BarSize::Regular.height_at(Reach::Desk), BarSize::Regular.height_at(Reach::Handheld));

    let tall = PARTS.map(|part| height(cx, part, "bar"));

    assert_eq!(tall, [desk, desk, handheld], "{PARTS:?}");
}

struct GivenNothing;

impl Render for GivenNothing {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().id("says").says("Words", window)
    }
}

#[gpui_kit::test]
#[should_panic(expected = "the window has no input: whatever opens it calls `Combination::give_to`")]
fn what_responds_to_the_input_of_a_window_given_no_combination_says_what_gives_it_one(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (_, cx) = cx.add_window_view(|_, _| GivenNothing);

    cx.update(|window, cx| window.draw(cx).clear(cx));
}

#[gpui_kit::test]
#[should_panic(expected = "the app has no combination: call `look::apply`")]
fn a_window_given_the_apps_combination_before_the_app_has_one_says_what_gives_it_one(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);

    cx.add_window_view(|window, cx| {
        Combination::give_the_apps_to(window, cx);
        GivenNothing
    });
}
