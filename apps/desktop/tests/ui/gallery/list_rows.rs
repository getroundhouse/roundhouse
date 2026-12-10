//! The pointer really is over each one under the pointer, one at a time, so each is drawn as the app draws it.

#![cfg(test)]

use std::sync::Arc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, v_flex};
use gpui_kit::{
    AnyElement, App, Context, ElementId, IntoElement, ParentElement as _, PlatformTextSystem, Render, Styled as _,
    Window, div, px, size,
};
use look::{IconSizing as _, RowSize, Type, Typeset as _};

use super::capture::Picture;
use super::headless::{self, Pointer};

/// In `docs/spec/screens/`.
pub(crate) const NAME: &str = "list-rows";
const MARGIN: f32 = 32.0;
const BETWEEN: f32 = 24.0;
const LIST: f32 = 320.0;
const POINTED: [&str; 3] = ["small-2", "regular-2", "large-2"];

fn rows(size: RowSize) -> [(&'static str, &'static str); 4] {
    match size {
        RowSize::Small => [("lib.rs", ""), ("mark.rs", ""), ("card.rs", ""), ("Cargo.toml", "")],
        RowSize::Regular => [("General", ""), ("Notifications", ""), ("Agents", ""), ("Git", "")],
        RowSize::Large => [
            ("Show PR state in the sidebar", "roundhouse"),
            ("Read settings from TOML", "signal-box"),
            ("Retry a failed setup", "signal-box"),
            ("Fix the login redirect", "roundhouse"),
        ],
    }
}

fn page_icon(name: &str) -> Lucide {
    match name {
        "General" => Lucide::Settings2,
        "Notifications" => Lucide::Bell,
        "Agents" => Lucide::Bot,
        _ => Lucide::GitBranch,
    }
}

fn row(
    size: RowSize,
    at: usize,
    (first, second): (&'static str, &'static str),
    window: &Window,
    cx: &App,
) -> AnyElement {
    let colors = look::colors(cx);
    let id = format!("{}-{at}", format!("{size:?}").to_lowercase());
    let row = look::list_row(ElementId::Name(id.into()), size).chosen(at == 0);
    match size {
        RowSize::Small => {
            row.child(look::file_icon(first, window, cx)).child(div().typeset_code(window, cx).child(first))
        }
        RowSize::Regular => row.child(Icon::new(page_icon(first)).sized(look::IconSize::Large, window)).child(first),
        RowSize::Large => row
            .child(look::chat_mark(look::Signal::Idle, look::Size::Inline, cx))
            .child(div().flex_1().text_color(colors.text_muted).child(first))
            .child(div().typeset(Type::Detail, window).text_color(colors.text_muted).child(second)),
    }
    .into_any_element()
}

fn list(size: RowSize, window: &Window, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    let ground = if size == RowSize::Large { colors.pane } else { colors.sidebar };
    v_flex()
        .gap(look::Space::Small)
        .child(div().typeset(Type::Detail, window).text_color(colors.text_muted).child(format!("{size:?}")))
        .child(
            v_flex()
                .w(px(LIST))
                .p(look::ROWS_INSET)
                .bg(ground)
                .children(rows(size).into_iter().enumerate().map(|(at, words)| row(size, at, words, window, cx))),
        )
        .into_any_element()
}

struct Sheet;

impl Render for Sheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = look::colors(cx);
        gpui_kit::component::h_flex()
            .size_full()
            .items_start()
            .gap(px(BETWEEN))
            .p(px(MARGIN))
            .bg(colors.pane)
            .text_color(colors.text)
            .children([RowSize::Small, RowSize::Regular, RowSize::Large].map(|size| list(size, window, cx)))
    }
}

/// At the app's scale, as the screens are.
pub(crate) fn draw(text_system: &Arc<dyn PlatformTextSystem>) -> Picture {
    let mut cx = headless::app(text_system);
    let size = size(px(MARGIN * 2.0 + LIST * 3.0 + BETWEEN * 2.0), px(MARGIN * 2.0 + 24.0 + 4.0 * 44.0 + 8.0));
    let pointed: Vec<(ElementId, Pointer)> =
        POINTED.iter().map(|id| (ElementId::Name((*id).into()), Pointer::Over)).collect();
    headless::draw_pointing(&mut cx, size, None, |_| Sheet, &pointed, |_| ()).0
}
