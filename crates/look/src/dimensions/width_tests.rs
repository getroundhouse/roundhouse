use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    Context, IntoElement, ParentElement as _, Render, TestAppContext, VisualTestContext, Window, div, px, size,
};

use super::{Combination, DrawnFor as _, Input, Reach, Width};

/// The width the window's own drawing found, and the width a part drawn for a compact layout found.
#[derive(Clone, Default)]
struct Found {
    window: Rc<Cell<Option<Width>>>,
    compact_part: Rc<Cell<Option<Width>>>,
}

struct Asks(Found);

impl Render for Asks {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.0.window.set(Some(Width::of(window)));
        let compact_part = self.0.compact_part.clone();
        div().child(Width::Compact.around(move |window, _| {
            compact_part.set(Some(Width::of(window)));
            div()
        }))
    }
}

/// A window of an app at `reach`, with the rem the kit's root gives it each frame.
fn open(reach: Reach, cx: &mut TestAppContext) -> (Found, &mut VisualTestContext) {
    cx.update(gpui_kit::init);
    cx.update(|cx| crate::apply(Combination { reach, input: Input::Pointer }, cx));
    let found = Found::default();
    let asks = found.clone();
    let (_, cx) = cx.add_window_view(move |window, cx| {
        Combination::give_the_apps_to(window, cx);
        window.set_rem_size(cx.theme().font_size);
        Asks(asks)
    });
    (found, cx)
}

/// The widths found once the window is `across` points wide.
fn at(across: f32, found: &Found, cx: &mut VisualTestContext) -> [Option<Width>; 2] {
    cx.simulate_resize(size(px(across), px(600.0)));
    cx.update(|window, cx| window.draw(cx).clear(cx));
    [found.window.get(), found.compact_part.get()]
}

#[test]
fn a_width_is_the_widest_whose_narrowest_fits() {
    let rems = [0.0, 39.9, 40.0, 63.9, 64.0, 200.0];

    let fitted = rems.map(Width::fits);

    assert_eq!(fitted, [Width::Compact, Width::Compact, Width::Regular, Width::Regular, Width::Wide, Width::Wide]);
}

#[gpui_kit::test]
fn a_desks_window_changes_width_as_its_resized_in_a_desks_rems(cx: &mut TestAppContext) {
    let (found, cx) = open(Reach::Desk, cx);

    let widths = [639.0, 640.0, 1023.0, 1024.0].map(|across| at(across, &found, cx)[0]);

    assert_eq!(widths, [Width::Compact, Width::Regular, Width::Regular, Width::Wide].map(Some));
}

#[gpui_kit::test]
fn a_handhelds_bigger_rem_gives_it_a_narrower_width_than_a_desks_at_the_same_size(cx: &mut TestAppContext) {
    let (found, cx) = open(Reach::Handheld, cx);

    let widths = [640.0, 1024.0].map(|across| at(across, &found, cx)[0]);

    assert_eq!(widths, [Width::Compact, Width::Regular].map(Some));
}

#[gpui_kit::test]
fn a_part_drawn_for_a_width_has_it_whatever_the_windows_is(cx: &mut TestAppContext) {
    let (found, cx) = open(Reach::Desk, cx);

    let drawn = at(1024.0, &found, cx);

    assert_eq!(drawn, [Some(Width::Wide), Some(Width::Compact)]);
}
