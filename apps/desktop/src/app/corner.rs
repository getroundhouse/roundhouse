use gpui_kit::component::IconName;
use gpui_kit::{Context, Div, IntoElement, ParentElement as _, Pixels, Styled as _, Window, div};

use super::{AppView, ConnectionFailure, Linking, TOP_STRIP, menu_button, title_bar};
use crate::ToggleSidebar;
use crate::menus::System;
use crate::sides::{self, Beside, MenusButton, Side, Sidebar};

const MENUS: MenusButton = if System::THIS.draws_the_menus() { MenusButton::InTheCorner } else { MenusButton::Absent };

impl AppView {
    /// Every view in the frame goes by this.
    pub(super) fn place_sidebars(&self, window: &mut Window, cx: &mut Context<Self>) {
        // Fit the underlying layout even in Settings so the switcher keeps its width in a narrow window.
        let pane = self.pane_to_draw().filter(|_| self.workspace_showing());
        let changes = pane.is_some_and(|pane| {
            if pane.read(cx).starting_chat() && !self.settings_open() {
                pane.update(cx, |pane, cx| pane.open_when_ready(window, cx));
            }
            pane.read(cx).lists_changes()
        });
        let buttons = title_bar::buttons_in_this_frame(window, cx);
        let above_the_header = self.error.is_some()
            || matches!(self.linking, Linking::Failed(ConnectionFailure::Unreachable) | Linking::Stopped(_))
            || (matches!(self.linking, Linking::Connecting) && Side::Left.state(cx) == Sidebar::Hidden);
        sides::place(Beside { changes, above_the_header }, buttons, MENUS, window, cx);
    }
}

/// The sidebar's toggle in the window's corner, over the sidebar while that shows and over the header while it doesn't,
/// so it never moves.
pub(super) fn corner(window: &Window, cx: &mut Context<AppView>) -> impl IntoElement {
    in_the_corner(sides::toggle_starts(window, cx), window).child(sidebar_toggle(cx))
}

/// It's there over Settings too, which has no sidebar to hide.
pub(super) fn menus(app: &AppView, window: &Window, cx: &mut Context<AppView>) -> Option<impl IntoElement> {
    match MENUS {
        MenusButton::Absent => None,
        MenusButton::InTheCorner => {
            Some(in_the_corner(sides::corner_starts(cx), window).child(menu_button::button(app, cx)))
        }
    }
}

fn in_the_corner(starts: Pixels, window: &Window) -> Div {
    div().absolute().top_0().left(starts).h(TOP_STRIP.height(window)).flex().items_center()
}

fn sidebar_toggle(cx: &mut Context<AppView>) -> look::Button {
    let says = match Side::Left.state(cx) {
        Sidebar::Open => "Hide sidebar",
        Sidebar::Hidden => "Show sidebar",
    };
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
