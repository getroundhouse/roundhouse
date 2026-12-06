use gpui_kit::component::IconName;
use gpui_kit::{Context, Div, IntoElement, ParentElement as _, Pixels, Styled as _, Window, div};

use super::TOP_STRIP;
use super::{AppView, menu_button, title_bar};
use crate::ToggleSidebar;
use crate::menus::System;
use crate::sides::{self, Beside, MenusButton, Side, Sidebar};

const MENUS: MenusButton = if System::THIS.draws_the_menus() { MenusButton::InTheCorner } else { MenusButton::Absent };

impl AppView {
    /// Every view in the frame goes by this.
    pub(super) fn place_sidebars(&self, window: &mut Window, cx: &mut Context<Self>) {
        let pane = self.pane_to_draw().filter(|_| !self.settings_open() && !self.home_showing());
        let changes = pane.is_some_and(|pane| pane.read(cx).lists_changes());
        let buttons = title_bar::buttons_in_this_frame(window, cx);
        sides::place(Beside { changes, above_the_header: self.error.is_some() }, buttons, MENUS, window, cx);
    }
}

/// The sidebar's toggle in the window's corner, over the sidebar while that shows and over the header while it doesn't,
/// so it never moves.
pub(super) fn corner(cx: &mut Context<AppView>) -> impl IntoElement {
    in_the_corner(sides::toggle_starts(cx)).child(sidebar_toggle(cx))
}

/// It's there over Settings too, which has no sidebar to hide.
pub(super) fn menus(app: &AppView, cx: &mut Context<AppView>) -> Option<impl IntoElement> {
    match MENUS {
        MenusButton::Absent => None,
        MenusButton::InTheCorner => Some(in_the_corner(sides::corner_starts(cx)).child(menu_button::button(app, cx))),
    }
}

fn in_the_corner(starts: Pixels) -> Div {
    div().absolute().top_0().left(starts).h(TOP_STRIP.height()).flex().items_center()
}

/// The button's tooltip says this, with the key that does the same.
fn toggle_says(sidebar: Sidebar) -> &'static str {
    match sidebar {
        Sidebar::Open => "Hide sidebar",
        Sidebar::Hidden => "Show sidebar",
    }
}

fn sidebar_toggle(cx: &mut Context<AppView>) -> look::Button {
    let says = toggle_says(Side::Left.chosen(cx).sidebar);
    look::icon_button("toggle-sidebar", look::ButtonKind::Borderless, look::ControlSize::Small, IconName::PanelLeft)
        .tooltip_with_action(says, &ToggleSidebar, None)
        .on_click(cx.listener(|_, _, _, cx| {
            // While the sidebar is hidden the button is over whatever is in the strip, such as an error, which would
            // take the click too.
            cx.stop_propagation();
            toggle_sidebar(cx);
        }))
}

pub(super) fn toggle_sidebar(cx: &mut Context<AppView>) {
    Side::Left.toggle(cx);
    cx.notify();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[spec_link::spec(
        "sidebar/hiding-and-widening.md",
        "the-button-at-the-window-s-top-left-hides-the-sidebar-and-shows-it-again"
    )]
    #[test]
    fn the_buttons_tooltip_says_what_a_press_does() {
        assert_eq!(toggle_says(Sidebar::Open), "Hide sidebar");
        assert_eq!(toggle_says(Sidebar::Hidden), "Show sidebar");
    }
}
