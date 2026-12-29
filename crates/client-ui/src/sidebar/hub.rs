//! Hub controls shared by the full switcher and the window corner.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::Icon;
use gpui_kit::{App, IntoElement as _, Styled as _, Window};
use look::{ButtonKind, ControlSize, IconSizing as _};

pub fn compact_hub(label: String, unavailable: Option<Lucide>, window: &Window, cx: &App) -> look::Button {
    let glyph = match unavailable {
        None => look::task_ring(look::TaskRing::Running, cx).into_any_element(),
        Some(icon) => Icon::new(icon)
            .sized(look::IconSize::Regular, window)
            .text_color(look::colors(cx).warning)
            .into_any_element(),
    };
    look::glyph_button("compact-hub", ButtonKind::Borderless, ControlSize::Small, glyph)
        .accessibility_label(label.clone())
        .tooltip(label)
}

pub fn start_hub() -> look::MenuRow {
    look::menu_row("Start the hub").icon(Lucide::Play)
}

pub fn retry_hub() -> look::MenuRow {
    look::menu_row("Try again now").icon(Lucide::RefreshCw)
}
