use gpui_kit::assets::IconName;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Context, IntoElement, ParentElement as _, Render, Styled as _, TestAppContext, Window, div, px};

use super::top_bar::LINE;
use crate::Combination;
use crate::control_sizes::ControlSize;
use crate::controls::{ButtonKind, icon_button};
use crate::dimensions::Reach;
use crate::heights::BarSize;
use crate::typography::{Type, rem};

#[test]
fn a_title_and_the_line_under_it_fit_the_bar_on_a_handheld() {
    let reach = Reach::Handheld;
    let size = |kind: Type| f32::from(kind.size_at(reach, rem(reach)));

    let lines = (size(Type::Body) + size(Type::Detail)) * LINE;

    assert!(lines <= f32::from(BarSize::Regular.height_at(reach)), "{lines}");
}

/// As wide as an iPhone's screen, in points.
const PHONE: f32 = 402.0;

struct Bar {
    menu: bool,
}

impl Render for Bar {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let more = icon_button("more", ButtonKind::Borderless, ControlSize::Large, IconName::Ellipsis);
        let bar = super::top_bar("Speed up opening a diff with thousands of changed lines").id("bar").end(more);
        let bar = if self.menu { bar.menu("title", |menu, _, _| menu) } else { bar };
        div().w(px(PHONE)).child(bar)
    }
}

#[gpui_kit::test]
fn a_title_too_long_for_its_room_gives_way_to_the_bars_buttons_whether_or_not_it_opens_a_menu(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    cx.update(|cx| crate::theme::apply(crate::Combination::COMPUTER, cx));
    let found = |window: &Window, id: &'static str| window.find(id).bounds();

    for menu in [false, true] {
        let (_, cx) = cx.add_window_view(|window, cx| {
            Combination::give_the_apps_to(window, cx);
            Bar { menu }
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));

        let (bar, more) = cx.update(|window, _| (found(window, "bar"), found(window, "more")));
        let title = cx.update(|window, _| menu.then(|| found(window, "title")));

        assert!(more.right() <= bar.right(), "with a menu: {menu}, the button at {more:?} is past the bar's end");
        if let Some(title) = title {
            assert!(title.right() <= more.left(), "the title at {title:?} runs into the button at {more:?}");
        }
    }
}
