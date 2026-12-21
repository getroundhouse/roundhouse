use gpui_kit::component::{IconName, h_flex};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, Pixels, Styled as _, WeakEntity, Window, div};
use look::Typeset as _;
use written_counts::whole;

use super::super::FileDiff;
use super::super::layout::{Band, Fold, STEP};
use crate::file_comments::Comments;

const BETWEEN_ARROWS: look::Space = look::Space::XSmall;

/// The band `band` between lines, filling the room the viewer keeps for it, whose numbers' column is `gutter` wide.
pub(in super::super) fn between(
    band: Option<&Band>,
    gutter: Pixels,
    view: &WeakEntity<FileDiff>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    match (band, view.upgrade()) {
        (Some(Band::Fold(fold)), _) => fold_row(fold, gutter, view, window, cx),
        (Some(band), Some(diff)) => Comments::card(band, diff.read(cx).comments.downgrade(), window, cx),
        _ => div().into_any_element(),
    }
}

/// The arrows in the numbers' column open [`STEP`] lines at a time, up from the change below or down from the change
/// above, or all of them at once when there are no more than that between two changes. A line tall, it reads as a
/// band across the code by its tint, with what it folds said where the code starts.
fn fold_row(fold: &Fold, gutter: Pixels, view: &WeakEntity<FileDiff>, window: &Window, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    let lines = fold.old.end - fold.old.start;
    let (start, end) = (fold.old.start, fold.old.end);
    let mut arrows = Vec::new();
    if fold.opens && !fold.top && !fold.end && lines <= STEP || fold.opens && fold.top && fold.end {
        arrows.push(("fold-all", IconName::ChevronsUpDown, format!("Show the {} lines", whole(lines)), start..end));
    } else if fold.opens {
        let shown = lines.min(STEP);
        if !fold.top {
            let below = format!("Show {} lines below", whole(shown));
            arrows.push(("fold-down", IconName::ChevronDown, below, start..start + shown));
        }
        if !fold.end {
            let above = format!("Show {} lines above", whole(shown));
            arrows.push(("fold-up", IconName::ChevronUp, above, end - shown..end));
        }
    }
    let arrows = arrows.into_iter().map(|(id, icon, tooltip, opens)| {
        let view = view.clone();
        look::icon_button((id, start), look::ButtonKind::Borderless, look::ControlSize::Small, icon)
            .tooltip(tooltip)
            .on_click(move |_, _, cx| {
                let _ = view.update(cx, |t, cx| t.open(opens.clone(), cx));
            })
    });
    let said = format!("{} unchanged line{}", whole(lines), if lines == 1 { "" } else { "s" });
    h_flex()
        .size_full()
        .items_center()
        .bg(colors.inset)
        .text_color(colors.text_muted)
        .child(h_flex().flex_none().w(gutter).justify_center().gap(BETWEEN_ARROWS).children(arrows))
        .child(div().typeset(look::Type::Detail, window).child(said))
        .into_any_element()
}

/// A fold's two arrows sit in the numbers' column, which side by side is a side's one column of numbers, so it's at
/// least as wide as both of them, apart.
pub(in super::super) fn gutter(window: &Window) -> Pixels {
    look::ControlSize::Small.height(window) * 2.0 + BETWEEN_ARROWS.size()
}
