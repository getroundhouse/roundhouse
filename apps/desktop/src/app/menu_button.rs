//! It keeps the kit's popup menu itself, rather than opening it with the kit's `dropdown_menu`, which keeps whether
//! it's open in the window's own state and opens it only from its button, so F10 couldn't.

use gpui_kit::base::Popup;
use gpui_kit::component::IconName;
use gpui_kit::component::menu::PopupMenu;
use gpui_kit::{
    Anchor, ClickEvent, Context, DismissEvent, Entity, FocusHandle, Focusable as _, IntoElement, Subscription, Window,
};

use super::AppView;

const BELOW: look::Space = look::Space::XSmall;

pub(super) struct OpenMenus {
    menu: Entity<PopupMenu>,
    /// Their items act on it, and it has focus again once they close.
    focus: Option<FocusHandle>,
    _closes: Subscription,
}

impl AppView {
    pub(super) fn toggle_menus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        if let Some(open) = self.menus_open.take() {
            if let Some(focus) = open.focus {
                window.focus(&focus, cx);
            }
            return;
        }
        // What GPUI keeps of the menus where it has no menu bar for them, as they were last given.
        let Some(menus) = cx.get_menus() else { return };
        let focus = window.focused(cx);
        let menu = crate::menus::popup(menus, focus.clone(), window, cx);
        // Choosing an item or pressing Escape closes them, and puts focus back.
        let closes = cx.subscribe_in(&menu, window, |t, _, _: &DismissEvent, _, cx| {
            t.menus_open = None;
            cx.notify();
        });
        menu.focus_handle(cx).focus(window, cx);
        self.menus_open = Some(OpenMenus { menu, focus, _closes: closes });
    }
}

/// It opens them as it's pressed, as a menu bar does.
pub(super) fn button(app: &AppView, cx: &mut Context<AppView>) -> impl IntoElement {
    let open = app.menus_open.as_ref().map(|open| open.menu.clone());
    let button = look::icon_button("menus", look::ButtonKind::Borderless, look::ControlSize::Small, IconName::Menu)
        .tooltip("Menu")
        .on(open.is_some())
        .on_press(cx.listener(|t, _, window, cx| {
            // While the sidebar is hidden the button is over whatever is in the strip, such as an error, which
            // would take the press too, and the strip would move the window.
            window.prevent_default();
            cx.stop_propagation();
            t.toggle_menus(window, cx);
        }))
        // Enter or Space on the button once Tab has reached it, which GPUI gives only what takes a click. A hand's
        // click opened the menus as it went down, and so did an assistive app's, which GPUI makes a press and a
        // release.
        .on_click(cx.listener(|t, event: &ClickEvent, window, cx| {
            if event.is_keyboard() {
                t.toggle_menus(window, cx);
            }
        }));
    let popup = Popup::new("menus-popup", button).anchor(Anchor::TopLeft).offset(BELOW.size());
    match open {
        Some(menu) => popup.content(menu),
        None => popup,
    }
}
