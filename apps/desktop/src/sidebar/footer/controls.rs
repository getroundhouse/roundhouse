use gpui_kit::assets::IconName as Lucide;
use gpui_kit::{Anchor, Context, IntoElement, Window};

use crate::OpenSettings;
use crate::app::AppView;

/// The history of `main`, newest first, since each merge to it is published as the next version.
pub(crate) const CHANGELOG: &str = "https://github.com/getroundhouse/roundhouse/commits/main";

fn faint_button(id: &'static str, icon: Lucide, name: &'static str) -> look::Button {
    look::icon_button(id, look::ButtonKind::Faint, look::ControlSize::Small, icon).accessibility_label(name)
}

/// Its menu opens upward toward the sidebar's left, so it stays over the sidebar.
pub(super) fn help() -> impl IntoElement {
    faint_button("help", Lucide::CircleQuestionMark, "Help").tooltip("Help").menu(
        Anchor::BottomRight,
        |menu: look::Menu, _: &mut Window, _| {
            let shortcuts =
                look::menu_row("Keyboard shortcuts…").icon(Lucide::Keyboard).on_choose(crate::app::open_shortcuts);
            let check = look::menu_row("Check for Updates")
                .icon(Lucide::RefreshCw)
                .on_choose(|_, cx| crate::updates::check_now(cx));
            let changelog =
                look::menu_row("Changelog").icon(Lucide::ScrollText).on_choose(|_, cx| cx.open_url(CHANGELOG));
            menu.row(shortcuts).separator().row(check).row(changelog)
        },
    )
}

pub(super) fn settings(cx: &mut Context<AppView>) -> impl IntoElement {
    faint_button("open-settings", Lucide::Settings, "Settings")
        .tooltip_with_action("Settings", &OpenSettings, None)
        .on_click(cx.listener(|t, _, window, cx| t.open_settings(window, cx)))
}
