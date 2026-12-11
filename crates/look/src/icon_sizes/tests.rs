use gpui_kit::component::{Icon, IconName, Sizable as _};
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, Styled as _, TestAppContext,
    Window, div,
};

use super::{IconSize, IconSizing as _};
use crate::dimensions::Reach;
use crate::typography::{Type, rem};
use crate::{Combination, ControlSize, spec_table};

#[test]
fn the_specs_table_has_every_icon_size_in_order_as_the_app_sizes_it() {
    let table: Vec<[String; 3]> = spec_table::rows("**Every size of an icon, by its name.**");

    let sized: Vec<[String; 3]> = IconSize::ALL.iter().map(|size| size.written()).collect();
    assert_eq!(table, sized, "docs/spec/look.md's table of icon sizes, against crates/look/src/icon_sizes/sizing.rs");
}

#[test]
fn an_icon_among_text_is_as_big_as_the_text() {
    for reach in Reach::ALL {
        let text = |kind: Type| kind.size_at(reach, rem(reach));

        assert_eq!(IconSize::Small.size_at(reach), text(Type::Detail), "{reach:?}");
        assert_eq!(IconSize::Regular.size_at(reach), text(Type::Body), "{reach:?}");
    }
}

struct Drawn(Icon);

impl Render for Drawn {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().flex().items_start().child(div().flex_none().debug_selector(|| "icon".into()).child(self.0.clone()))
    }
}

/// In a window at a desk's reach.
fn drawn(cx: &mut TestAppContext, icon: impl FnOnce(&Window) -> Icon + 'static) -> [Pixels; 2] {
    let (_, cx) = cx.add_window_view(move |window, _| {
        Combination::COMPUTER.give_to(window);
        Drawn(icon(window))
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let bounds = cx.debug_bounds("icon").unwrap();
    [bounds.size.width, bounds.size.height]
}

#[gpui_kit::test]
fn an_icon_is_drawn_as_big_as_its_size(cx: &mut TestAppContext) {
    for &size in IconSize::ALL {
        let drawn = drawn(cx, move |window| Icon::new(IconName::Check).sized(size, window));

        assert_eq!(drawn, [size.size_at(Reach::Desk); 2], "{size:?}");
    }
}

/// The kit's Copy button sizes its icon by the kit's size, inside it, where a style from outside doesn't reach.
#[gpui_kit::test]
fn a_copy_buttons_icon_is_a_small_squares(cx: &mut TestAppContext) {
    let icon = Icon::new(IconName::Copy).with_size(crate::copy::KIT_SIZE);

    assert_eq!(drawn(cx, |_| icon), [ControlSize::Small.icon().size_at(Reach::Desk); 2]);
}
