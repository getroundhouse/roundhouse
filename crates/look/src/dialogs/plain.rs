use std::rc::Rc;

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::dialog::{Dialog as KitDialog, DialogClose};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, Pixels, Styled as _, Window, px, transparent_black};

use crate::shape::{Corner, Shaped as _};

/// Returns whether the dialog closes after it.
type Confirm = Rc<dyn Fn(&mut Window, &mut App) -> bool>;

type Closed = Rc<dyn Fn(&mut Window, &mut App)>;

/// It draws its own fill, edge and a card's corners, since it's what's in it that says how it looks.
pub fn plain_dialog(shown: impl IntoElement, width: Pixels) -> PlainDialog {
    PlainDialog {
        shown: shown.into_any_element(),
        width,
        centered: false,
        click_closes: false,
        on_confirm: None,
        on_close: None,
    }
}

pub fn open_plain_dialog(
    window: &mut Window,
    cx: &mut App,
    build: impl Fn(&mut Window, &mut App) -> PlainDialog + 'static,
) {
    window.open_dialog(cx, move |surface, window, cx| build(window, cx).drawn(surface));
}

#[must_use]
pub struct PlainDialog {
    shown: AnyElement,
    width: Pixels,
    centered: bool,
    click_closes: bool,
    on_confirm: Option<Confirm>,
    on_close: Option<Closed>,
}

impl PlainDialog {
    /// Centres it in the window, rather than near its top.
    pub fn centered(mut self) -> Self {
        self.centered = true;
        self
    }

    /// Makes a click anywhere in it close it, for one with nothing in it to press.
    pub fn click_closes(mut self) -> Self {
        self.click_closes = true;
        self
    }

    /// Returns whether it closes then. Without one, Enter closes it.
    pub fn on_confirm(mut self, confirm: impl Fn(&mut Window, &mut App) -> bool + 'static) -> Self {
        self.on_confirm = Some(Rc::new(confirm));
        self
    }

    /// Nothing is done when the app closes it itself, with [`crate::close_dialog`].
    pub fn on_close(mut self, closed: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(closed));
        self
    }

    /// Draws it in the kit's dialog `surface`, with none of the surface's own padding, fill, edge or least height.
    fn drawn(self, surface: KitDialog) -> KitDialog {
        let (on_confirm, on_close) = (self.on_confirm, self.on_close);
        surface
            .p_0()
            .min_h(px(0.))
            .w(self.width)
            .close_button(false)
            .bg(transparent_black())
            .border_0()
            .corners(Corner::Card)
            .when(self.centered, KitDialog::centered)
            .map(|surface| {
                if self.click_closes {
                    surface.child(DialogClose::new().child(self.shown))
                } else {
                    surface.child(self.shown)
                }
            })
            .on_ok(move |_, window, cx| on_confirm.as_ref().is_none_or(|confirm| confirm(window, cx)))
            .when_some(on_close, |surface, closed| surface.on_close(move |_, window, cx| closed(window, cx)))
    }
}
