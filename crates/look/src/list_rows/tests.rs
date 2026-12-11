use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, Styled as _, TestAppContext,
    TestSupportExt as _, Window, div, px,
};

use super::list_row;
use crate::dimensions::{Combination, DrawnFor as _, Width};
use crate::heights::RowSize;

/// A row that opens another screen, drawn for each width, holding what takes the room the chevron leaves.
struct ForEachWidth;

impl Render for ForEachWidth {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().children(Width::ALL.map(|width| {
            width.around(move |_, _| {
                let held = div().id(width.name()).test_support().flex_1().h(px(10.0));
                div().w(px(300.0)).child(list_row("row", RowSize::Regular).opens().child(held))
            })
        }))
    }
}

#[gpui_kit::test]
fn only_a_compact_layouts_row_that_opens_another_screen_has_a_chevron(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    cx.update(|cx| crate::apply(Combination::PHONE, cx));
    let (_, cx) = cx.add_window_view(|window, cx| {
        Combination::give_the_apps_to(window, cx);
        ForEachWidth
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));

    let held: [Pixels; 3] =
        cx.update(|window, _| Width::ALL.map(|width| window.find(width.name()).bounds().size.width));

    assert!(held[0] < held[1], "the chevron takes room from what a compact row holds: {held:?}");
    assert_eq!(held[1], held[2], "{held:?}");
}
