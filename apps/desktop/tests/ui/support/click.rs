#![cfg(test)]

use gpui_kit::base::test_support::snapshots;
use gpui_kit::test::{ElementSnapshot, TestWindowExt as _};
use gpui_kit::{
    App, AppContext as _, ElementId, InputEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Point, Window, point, px,
};

use super::Ui;

/// How many moves a drag is made in, so what follows the pointer is drawn on the way, not only where it's let go.
const DRAG_STEPS: u16 = 8;

/// The pointer moves a pixel while the button is down, as in a quick press, so what goes wrong only when the pointer
/// moves under a press shows. It finds it in a fresh frame and only clicks it if it can be seen.
pub(crate) fn click(window: &mut Window, id: impl Into<ElementId>, cx: &mut App) {
    window.render_frame(cx);
    click_drawn(window, id, cx);
}

/// Like [`click`], when the caller has already let GPUI draw every view that changed.
fn click_drawn(window: &mut Window, id: impl Into<ElementId>, cx: &mut App) {
    let id = id.into();
    let target = window.find(id.clone());
    pressable(&target, &format!("{id:?}"));
    click_at(window, target.bounds().center(), cx);
}

fn right_click_drawn(window: &mut Window, id: impl Into<ElementId>, cx: &mut App) {
    let id = id.into();
    let target = window.find(id.clone());
    assert!(target.visible(), "{id:?} can't be seen, so it can't be right-clicked");
    let at = target.bounds().center();
    press_and_let_go(window, MouseButton::Right, at, at, cx);
}

/// A test that clicked a button that's off would fail later at its time limit, saying only what didn't come. A test of
/// what a press on one that's off does presses it with [`click_at`].
pub(crate) fn pressable(target: &ElementSnapshot, named: &str) {
    assert!(target.visible(), "{named} can't be seen, so it can't be clicked");
    assert!(
        target.disabled() != Some(true),
        "{named} is off, so a click on it would do nothing: wait for it to come on before clicking it"
    );
}

/// Clicks at `at`, for a place with nothing to find it by, such as the backdrop around a dialog.
pub(crate) fn click_at(window: &mut Window, at: Point<Pixels>, cx: &mut App) {
    press_and_let_go(window, MouseButton::Left, at, at + point(px(1.0), px(0.0)), cx);
}

/// Not the kit's `pointer_move`, `pointer_down` and `pointer_up`, each of which redraws the whole window, which would
/// hide a view that forgot to `notify`.
fn press_and_let_go(window: &mut Window, button: MouseButton, down: Point<Pixels>, up: Point<Pixels>, cx: &mut App) {
    let modifiers = window.modifiers();
    let move_to = |position, pressed_button| MouseMoveEvent { position, pressed_button, modifiers }.to_platform_input();
    window.dispatch_event(move_to(down, None), cx);
    let press = MouseDownEvent { button, position: down, modifiers, click_count: 1, first_mouse: false };
    window.dispatch_event(press.to_platform_input(), cx);
    if up != down {
        window.dispatch_event(move_to(up, Some(button)), cx);
    }
    let let_go = MouseUpEvent { button, position: up, modifiers, click_count: 1 };
    window.dispatch_event(let_go.to_platform_input(), cx);
}

pub(crate) fn under_the_middle_of(window: &Window, id: impl Into<ElementId>) -> String {
    under_the_point(window, window.find(id).bounds().center())
}

pub(crate) fn under_the_point(window: &Window, at: Point<Pixels>) -> String {
    let under = snapshots(window).into_iter().filter(|element| element.visible() && element.bounds().contains(&at));
    let named = under.map(|element| format!("{:?} {:?}", element.path().last(), element.label()));
    named.collect::<Vec<_>>().join(", ")
}

impl Ui<'_> {
    pub(crate) fn click(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        self.frame();
        self.cx.update_window(self.handle, |_, window, cx| click_drawn(window, id, cx)).unwrap();
        self.frame();
    }

    pub(crate) fn right_click(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        self.frame();
        self.cx.update_window(self.handle, |_, window, cx| right_click_drawn(window, id, cx)).unwrap();
        self.frame();
    }

    pub(crate) fn right_click_at(&mut self, at: Point<Pixels>) {
        self.frame();
        self.cx
            .update_window(self.handle, |_, window, cx| press_and_let_go(window, MouseButton::Right, at, at, cx))
            .unwrap();
        self.frame();
    }

    pub(crate) fn click_at(&mut self, at: Point<Pixels>) {
        self.frame();
        self.cx.update_window(self.handle, |_, window, cx| click_at(window, at, cx)).unwrap();
        self.frame();
    }

    pub(crate) fn drag(&mut self, from: Point<Pixels>, to: Point<Pixels>) {
        self.frame();
        let modifiers = self.cx.update_window(self.handle, |_, window, _| window.modifiers()).unwrap();
        self.send(MouseMoveEvent { position: from, pressed_button: None, modifiers });
        self.send(MouseDownEvent {
            button: MouseButton::Left,
            position: from,
            modifiers,
            click_count: 1,
            first_mouse: false,
        });
        for step in 1..=DRAG_STEPS {
            let fraction = f32::from(step) / f32::from(DRAG_STEPS);
            let position = point(from.x + (to.x - from.x) * fraction, from.y + (to.y - from.y) * fraction);
            self.send(MouseMoveEvent { position, pressed_button: Some(MouseButton::Left), modifiers });
        }
        self.send(MouseUpEvent { button: MouseButton::Left, position: to, modifiers, click_count: 1 });
    }

    pub(crate) fn send(&mut self, event: impl InputEvent) {
        let event = event.to_platform_input();
        self.cx.update_window(self.handle, |_, window, cx| window.dispatch_event(event, cx)).unwrap();
        self.frame();
    }
}

mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui_kit::{
        AnyWindowHandle, AppContext as _, Context, IntoElement, ParentElement as _, Render, TestAppContext, Window, div,
    };
    use look::{ButtonKind, ControlSize};

    use super::click;

    struct Two(Rc<Cell<usize>>);

    impl Render for Two {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let button = |id: &'static str| {
                let presses = self.0.clone();
                look::button(id, ButtonKind::Outlined, ControlSize::Regular, id)
                    .on_click(move |_, _, _| presses.set(presses.get() + 1))
            };
            div().child(button("on")).child(button("off").off(true))
        }
    }

    fn two(cx: &mut TestAppContext) -> (AnyWindowHandle, Rc<Cell<usize>>) {
        cx.update(gpui_kit::init);
        cx.update(|cx| look::apply(look::Combination::COMPUTER, cx));
        let presses = Rc::new(Cell::new(0));
        let window = cx.add_window({
            let presses = presses.clone();
            move |window, cx| {
                look::Combination::give_the_apps_to(window, cx);
                Two(presses)
            }
        });
        (window.into(), presses)
    }

    #[gpui_kit::test]
    fn a_click_presses_a_button_thats_on(cx: &mut TestAppContext) {
        let (window, presses) = two(cx);

        cx.update_window(window, |_, window, cx| click(window, "on", cx)).unwrap();

        assert_eq!(presses.get(), 1);
    }

    #[gpui_kit::test]
    #[should_panic(expected = "Name(\"off\") is off, so a click on it would do nothing")]
    fn a_click_on_a_button_thats_off_fails_and_names_it(cx: &mut TestAppContext) {
        let (window, _) = two(cx);

        cx.update_window(window, |_, window, cx| click(window, "off", cx)).unwrap();
    }
}
