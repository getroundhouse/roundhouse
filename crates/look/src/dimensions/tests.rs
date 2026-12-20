use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    App, AppContext as _, Context, InteractiveElement as _, IntoElement, Modifiers, ParentElement as _, Pixels, Render,
    RenderOnce, StatefulInteractiveElement as _, Styled as _, TestAppContext, TestSupportExt as _, VisualTestContext,
    Window, canvas, deferred, div, px, rems, uniform_list,
};

use super::{Combination, DrawnFor as _, Reach};
use crate::bars::{BarKind, bar};
use crate::heights::BarSize;
use crate::typography::rem;

fn a_bar(id: &'static str) -> impl IntoElement {
    bar(BarKind::Words, BarSize::Regular).id(id)
}

/// How big the kit's own text is, in rems, as a desk's body text is.
const KITS_TEXT: f32 = 0.875;

/// As tall as the kit's own text, which the rem it's drawn at sizes.
fn as_tall_as_the_kits_text(id: &'static str) -> impl IntoElement {
    div().id(id).test_support().size(rems(KITS_TEXT))
}

/// How big `reach`'s rem makes the kit's text, to the pixel, as it's laid out.
fn kits_text(reach: Reach) -> Pixels {
    (rem(reach) * KITS_TEXT).round()
}

/// The reach each step of drawing found, by what asked.
type Found = Rc<RefCell<Vec<(&'static str, Reach)>>>;

/// Asks for the reach as it's built, as it's placed and as it's painted, since no size asks in the last two yet.
#[derive(IntoElement)]
struct Asks(&'static str, Found);

impl RenderOnce for Asks {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let Asks(name, found) = self;
        let ask = move |window: &Window| found.borrow_mut().push((name, Reach::of(window)));
        ask(window);
        let (placed, painted) = (ask.clone(), ask);
        div()
            .size(px(10.0))
            .on_children_prepainted(move |_, window, _| placed(window))
            .child(canvas(|_, _, _| (), move |_, (), window, _| painted(window)).size_full())
    }
}

struct Tip(Found);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(100.0))
            .child(a_bar("in the tip"))
            .child(as_tall_as_the_kits_text("sized in rems in the tip"))
            .child(Asks("the tip", self.0.clone()))
    }
}

/// A desk's window with a part of it drawn for a handheld.
struct BothReaches(Found);

impl Render for BothReaches {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let found = self.0.clone();
        let handheld = Reach::Handheld.around(move |_, _| {
            let rows =
                uniform_list("rows", 1, |_, _, _| vec![a_bar("in a deferred list's row")]).w(px(100.0)).h(px(100.0));
            let late = div()
                .w(px(100.0))
                .child(a_bar("in a deferred draw"))
                .child(as_tall_as_the_kits_text("sized in rems in a deferred draw"))
                .child(rows)
                .child(Asks("the deferred draw", found.clone()));
            let tip = move |_: &mut Window, cx: &mut App| cx.new(|_| Tip(found.clone())).into();
            div()
                .child(a_bar("in the part"))
                .child(as_tall_as_the_kits_text("sized in rems in the part"))
                .child(deferred(late))
                .child(div().id("with a tip").test_support().size(px(20.0)).tooltip(tip))
        });
        div()
            .w(px(300.0))
            .child(a_bar("in the window"))
            .child(as_tall_as_the_kits_text("sized in rems in the window"))
            .child(handheld)
    }
}

fn open(cx: &mut TestAppContext) -> (&mut VisualTestContext, Found) {
    cx.update(gpui_kit::init);
    cx.update(|cx| crate::theme::apply(crate::Combination::COMPUTER, cx));
    let found = Found::default();
    let (_, cx) = cx.add_window_view({
        let found = found.clone();
        |window, cx| {
            Combination::give_the_apps_to(window, cx);
            BothReaches(found)
        }
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    (cx, found)
}

fn rest_on_what_has_the_tip(cx: &mut VisualTestContext) {
    let over = cx.update(|window, _| window.find("with a tip").bounds().center());
    cx.simulate_mouse_move(over, None, Modifiers::default());
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        window.draw(cx).clear(cx);
    });
}

fn height(cx: &mut VisualTestContext, id: &'static str) -> Pixels {
    cx.update(|window, _| window.find(id).bounds().size.height)
}

/// Built, placed and painted, once each at least.
#[track_caller]
fn every_step_found_a_handheld(found: &Found, asked: &str) {
    let reaches: Vec<Reach> =
        found.borrow().iter().filter(|(name, _)| *name == asked).map(|(_, reach)| *reach).collect();
    assert!(reaches.len() >= 3, "{asked} asked {} times", reaches.len());
    assert!(reaches.iter().all(|reach| *reach == Reach::Handheld), "{asked} found {reaches:?}");
}

#[gpui_kit::test]
fn part_of_a_window_is_drawn_for_another_reach_than_the_rest_of_it(cx: &mut TestAppContext) {
    let (cx, _) = open(cx);
    let (desk, handheld) = (BarSize::Regular.height_at(Reach::Desk), BarSize::Regular.height_at(Reach::Handheld));
    assert_ne!(desk, handheld);

    assert_eq!(height(cx, "in the window"), desk);
    for drawn_late in ["in the part", "in a deferred draw", "in a deferred list's row"] {
        assert_eq!(height(cx, drawn_late), handheld, "{drawn_late}");
    }
}

#[gpui_kit::test]
fn a_deferred_draw_is_placed_and_painted_for_the_reach_of_where_it_was_deferred(cx: &mut TestAppContext) {
    let (_, found) = open(cx);

    every_step_found_a_handheld(&found, "the deferred draw");
}

#[gpui_kit::test]
fn a_tooltip_is_drawn_for_the_reach_of_what_its_on(cx: &mut TestAppContext) {
    let (cx, found) = open(cx);

    rest_on_what_has_the_tip(cx);

    assert_eq!(height(cx, "in the tip"), BarSize::Regular.height_at(Reach::Handheld));
    every_step_found_a_handheld(&found, "the tip");
}

#[gpui_kit::test]
fn what_a_part_sizes_in_rems_is_sized_by_the_rem_of_the_reach_its_drawn_for(cx: &mut TestAppContext) {
    let (cx, _) = open(cx);
    assert_ne!(kits_text(Reach::Desk), kits_text(Reach::Handheld));

    rest_on_what_has_the_tip(cx);

    assert_eq!(height(cx, "sized in rems in the window"), kits_text(Reach::Desk));
    for drawn_late in ["sized in rems in the part", "sized in rems in a deferred draw", "sized in rems in the tip"] {
        assert_eq!(height(cx, drawn_late), kits_text(Reach::Handheld), "{drawn_late}");
    }
}

struct NoReach;

impl Render for NoReach {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        a_bar("in the window")
    }
}

#[gpui_kit::test]
#[should_panic(expected = "the window has no reach: whatever opens it calls `Combination::give_to`")]
fn a_size_asked_of_a_window_given_no_reach_says_what_gives_it_one(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    cx.update(|cx| crate::theme::apply(crate::Combination::COMPUTER, cx));
    let (_, cx) = cx.add_window_view(|_, _| NoReach);

    cx.update(|window, cx| window.draw(cx).clear(cx));
}
