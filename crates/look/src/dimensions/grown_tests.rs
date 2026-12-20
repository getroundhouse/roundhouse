//! What has a fixed size, rather than a foundation's, is larger on a handheld by as much as the text it holds or sits
//! beside, so what's in it keeps its room.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, Size, Styled as _,
    TestAppContext, TestSupportExt as _, Window, hsla,
};

use super::{Combination, Input, Reach};
use crate::{
    BadgeKind, CacheMark, ChipKind, ChipSize, KeyKind, PillKind, badge, cache_mark, chip, copy_button, key, label,
    pill, toggle,
};

const PARTS: [&str; 9] = ["chip", "small chip", "pill", "badge", "label", "key", "cache mark", "toggle", "copy"];

/// Each part, at its own size, by its name in [`PARTS`].
struct Parts;

impl Render for Parts {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let one = |id: &'static str, part: AnyElement| h_flex().id(id).test_support().child(part);
        let muted = crate::colors(cx).text_muted;
        v_flex().items_start().children([
            one("chip", chip(ChipKind::File, ChipSize::Regular, "notice").into_any_element()),
            one("small chip", chip(ChipKind::File, ChipSize::Small, "hub").into_any_element()),
            one("pill", pill(PillKind::Plain, "rg notice").into_any_element()),
            one("badge", badge(BadgeKind::Plain, "Ready").into_any_element()),
            one("label", label("bug", hsla(0.0, 0.7, 0.5, 1.0), crate::colors(cx).pane).into_any_element()),
            one("key", key(KeyKind::Capped, "cmd-k").into_any_element()),
            one("cache mark", cache_mark(CacheMark::Clock, muted).into_any_element()),
            one("toggle", toggle("on", true).into_any_element()),
            one("copy", copy_button("copy-it", "words", "Copy", window, cx).into_any_element()),
        ])
    }
}

/// Each of [`PARTS`] as it's drawn at `reach`, with a pointer, since a key shows only with one.
fn drawn(cx: &mut TestAppContext, reach: Reach) -> Vec<Size<Pixels>> {
    let combination = Combination { reach, input: Input::Pointer };
    cx.update(gpui_kit::init);
    cx.update(|cx| crate::theme::apply(combination, cx));
    let (_, cx) = cx.add_window_view(|window, _| {
        combination.give_to(window);
        Parts
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.update(|window, _| PARTS.iter().map(|id| window.find(*id).bounds().size).collect())
}

/// How tall each is.
fn heights(drawn: &[Size<Pixels>]) -> Vec<f32> {
    drawn.iter().map(|drawn| f32::from(drawn.height)).collect()
}

/// How wide each is that has no words, so its width is set: the cache mark, the toggle and the copy button.
fn widths_without_words(drawn: &[Size<Pixels>]) -> Vec<f32> {
    drawn[6..].iter().map(|drawn| f32::from(drawn.width)).collect()
}

#[gpui_kit::test]
fn at_a_desk_each_is_as_it_was(cx: &mut TestAppContext) {
    let drawn = drawn(cx, Reach::Desk);

    assert_eq!(heights(&drawn), [24.0, 20.0, 24.0, 18.0, 18.0, 16.0, 11.0, 20.0, 24.0], "{PARTS:?}");
    assert_eq!(widths_without_words(&drawn), [11.0, 36.0, 24.0]);
}

#[gpui_kit::test]
fn on_a_handheld_each_is_larger_with_its_text(cx: &mut TestAppContext) {
    let drawn = drawn(cx, Reach::Handheld);

    assert_eq!(heights(&drawn), [32.0, 24.0, 32.0, 22.0, 22.0, 19.0, 14.0, 24.0, 32.0], "{PARTS:?}");
    assert_eq!(widths_without_words(&drawn), [14.0, 44.0, 32.0]);
}
