use gpui_kit::assets::IconName;
use gpui_kit::{
    App, ClickEvent, Div, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, SharedString,
    Styled as _, Window, div, px,
};

use super::{Button, compact, compact_icon_button};
use crate::Input;

pub(crate) const PREVIEW: &str = "removable-preview";

/// Room above the preview for the part of the target that reaches past the image.
pub fn preview_overhang(window: &Window) -> Pixels {
    compact::SIZE.height(window) / 2.0 - px(6.0)
}

/// Put the remove button on a draft image. Leave room for [`preview_overhang`] above the row.
pub fn removable_preview(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    preview: impl IntoElement,
    remove: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let close = compact_icon_button(id, IconName::Close, window, cx)
        .accessibility_label(label)
        .shown_while_over(PREVIEW)
        .keeps_its_press()
        .on_click(remove);
    placed(preview, close, window)
}

pub(crate) fn placed(preview: impl IntoElement, close: Button, window: &Window) -> Div {
    // Keep the whole target in the hover group so it stays visible on the way to the corner.
    let above = preview_overhang(window);
    let item = div().relative().group(PREVIEW).flex_none().pt(above).mt(-above);
    let item = match Input::of(window) {
        Input::Pointer => item.pr(above).mr(-above),
        Input::Touch => item.pr(compact::SIZE.height(window) / 2.0),
    };
    item.child(preview).child(div().absolute().top_0().right_0().child(close))
}

#[cfg(test)]
mod tests {
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{
        Context, Hsla, Modifiers, MouseButton, Render, TestAppContext, TestSupportExt as _, VisualTestContext, point,
        size,
    };

    use super::*;
    use crate::{Colors, Combination, ControlSize, colors};

    #[derive(Default)]
    struct Draft {
        removed: bool,
    }

    impl Render for Draft {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let image = div().id("photo").test_support().w(px(29.0)).h(px(64.0));
            let remove = cx.listener(|draft, _, _, _| draft.removed = true);
            div().flex().p(px(40.0)).child(removable_preview("remove", "Remove photo.png", image, remove, window, cx))
        }
    }

    fn check_face(cx: &mut VisualTestContext, fill: fn(&Colors) -> Hsla, visible: bool) {
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            let c = colors(cx);
            let expected: gpui_kit::Background = fill(c).into();
            let quads = window.painted_quads();
            assert_eq!(quads.iter().any(|quad| quad.background == expected), visible, "{expected:?}");
        });
    }

    #[gpui_kit::test]
    fn the_remove_button_keeps_its_full_target_outside_the_image(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        for combination in [Combination::COMPUTER, Combination::PHONE] {
            cx.update(|cx| crate::apply(combination, cx));
            let (draft, cx) = cx.add_window_view(|window, cx| {
                Combination::give_the_apps_to(window, cx);
                Draft::default()
            });
            let (image, target) = cx.update(|window, cx| {
                window.draw(cx).clear(cx);
                let image = window.find("photo").bounds();
                let button = window.find("remove");
                assert_eq!(button.label(), Some("Remove photo.png"));
                let side = ControlSize::Small.height(window);
                assert_eq!(button.bounds().size, size(side, side));
                (image, button.bounds())
            });
            let over = point(target.right() - px(1.0), target.center().y);
            assert!(over.x > image.right());
            check_face(cx, |c| c.raised, combination.input == Input::Touch);
            if combination.input == Input::Pointer {
                cx.simulate_keystrokes("a");
                cx.update(Window::focus_next);
                check_face(cx, |c| c.raised, true);
                cx.update(Window::blur);
            }
            cx.simulate_mouse_move(image.center(), None, Modifiers::default());
            check_face(cx, |c| c.raised, true);
            cx.simulate_mouse_move(over, None, Modifiers::default());
            if combination.input == Input::Pointer {
                check_face(cx, |c| c.raised_pressed, true);
            }
            cx.simulate_mouse_down(over, MouseButton::Left, Modifiers::default());
            check_face(cx, |c| c.button, true);
            cx.simulate_mouse_up(over, MouseButton::Left, Modifiers::default());
            assert!(cx.update(|_, cx| draft.read(cx).removed), "{combination:?}");
        }
    }
}
