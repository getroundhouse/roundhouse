use gpui_kit::component::input::InputState;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _, TestAppContext, Window, px,
};

use super::FieldKind;
use crate::{Combination, ControlSize, Space, field, spec_table};

#[test]
fn the_specs_table_has_every_kind_of_field_in_order() {
    let table: Vec<[String; 1]> = spec_table::rows("**Every kind of field, by its name.**");

    let kinds: Vec<[String; 1]> = FieldKind::ALL.iter().map(|kind| kind.written()).collect();
    assert_eq!(table, kinds, "docs/spec/components.md's table of kinds of field, against crates/look/src/fields");
}

struct Form {
    name: Entity<InputState>,
    url: Entity<InputState>,
    taken: bool,
}

impl Render for Form {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let name = field("name", &self.name, FieldKind::Boxed, ControlSize::Large)
            .accessibility_label("Name")
            .when(self.taken, |name| name.correction("Name taken"));
        v_flex().w(px(280.0)).child(name).child(field("url", &self.url, FieldKind::Boxed, ControlSize::Large))
    }
}

#[gpui_kit::test]
fn a_short_correction_stays_beside_the_name_as_it_scrolls(cx: &mut TestAppContext) {
    const VALUE: &str = "Production builds and integration tests for Apple silicon";
    cx.update(gpui_kit::init);
    cx.update(|cx| crate::apply(Combination::COMPUTER, cx));
    let (form, cx) = cx.add_window_view(|window, cx| {
        Combination::give_the_apps_to(window, cx);
        let name = cx.new(|cx| InputState::new(window, cx).default_value(VALUE));
        name.update(cx, |input, cx| input.focus(window, cx));
        Form { name, url: cx.new(|cx| InputState::new(window, cx)), taken: false }
    });
    let (input, url) = cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        assert!(window.painted_quads().iter().all(|quad| quad.background.as_solid().is_some()));
        form.update(cx, |form, cx| {
            form.taken = true;
            cx.notify();
        });
        (form.read(cx).name.clone(), window.find("url").bounds())
    });
    let mut select = |range| {
        cx.update(|window, cx| {
            input.update(cx, |state, cx| state.set_selected_range(range, cx));
            window.draw(cx).clear(cx);
            assert_eq!(window.find("url").bounds(), url);
            let state = input.read(cx);
            let bounds = state.input_bounds();
            let selected = state.range_to_bounds(&state.selected_range()).unwrap();
            let mut fades = [px(0.0); 2];
            for quad in window.painted_quads().iter().filter(|quad| quad.background.as_solid().is_none()) {
                let left = px(quad.bounds.left().0 / window.scale_factor());
                let right = px(quad.bounds.right().0 / window.scale_factor());
                if left == bounds.left() {
                    fades[0] = right - left;
                } else {
                    assert_eq!(right, bounds.right());
                    fades[1] = right - left;
                }
                for x in [selected.left(), selected.right()] {
                    assert!(x <= left || x >= right, "selection edge {x:?} under {left:?}..{right:?}");
                }
            }
            fades
        })
    };
    let fade = Space::XLarge.size();
    let end = VALUE.len();
    assert_eq!(select(0..0), [px(0.0), fade]);
    // Extend a selection one character at a time until its end scrolls the beginning out of view.
    let mut widths = (1..end).map(|i| select(0..i)).take_while(|[left, _]| *left == px(0.0));
    assert!(widths.any(|[_, right]| right < fade));
    assert_eq!(select(end..end), [fade, px(0.0)]);
    assert_eq!(select(end - 7..end), [fade, px(0.0)]);
    assert_eq!(select(0..0), [px(0.0), fade]);
    cx.update(|window, cx| {
        input.update(cx, |state, cx| state.set_value("Gmail", window, cx));
        window.draw(cx).clear(cx);
        assert!(window.painted_quads().iter().all(|quad| quad.background.as_solid().is_some()));
        assert_eq!(window.find("url").bounds(), url);
    });
}
