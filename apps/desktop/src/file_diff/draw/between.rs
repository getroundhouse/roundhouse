use gpui_kit::component::{IconName, h_flex};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, Pixels, Styled as _, WeakEntity, div};
use look::Typeset as _;
use std::ops::Range;
use written_counts::whole;

use super::super::FileDiff;
use super::super::annotations::{comment_card, draft_card};
use super::super::layout::{Band, Fold, STEP};

const BETWEEN_ARROWS: look::Space = look::Space::XSmall;

/// The band `band` between lines, filling the room the viewer keeps for it, whose numbers' column is `gutter` wide.
pub(in super::super) fn between(
    band: Option<&Band>,
    gutter: Pixels,
    view: WeakEntity<FileDiff>,
    cx: &App,
) -> AnyElement {
    let Some(diff) = view.upgrade() else { return div().into_any_element() };
    let diff = diff.read(cx);
    let card = match band {
        Some(Band::Fold(fold)) => return fold_row(fold, gutter, &view, cx),
        Some(Band::Comment(id)) => match diff.review.read(cx).comments.iter().find(|comment| &comment.id == id) {
            Some(comment) => comment_card(comment.clone(), view, cx),
            None => return div().into_any_element(),
        },
        Some(Band::Draft) => match &diff.draft {
            Some(draft) => draft_card(&draft.input, &draft.dictation, draft.editing.is_some(), view, cx),
            None => return div().into_any_element(),
        },
        None => return div().into_any_element(),
    };
    // The rows kept for a card are whole lines, so its band fills what's left of them below it. Its text has the
    // code's line height, as it had among the lines, so a card of a line of text and its buttons is whole lines.
    div()
        .size_full()
        .line_height(look::CodeLines::File.height())
        .bg(look::colors(cx).raised)
        .child(card)
        .into_any_element()
}

/// The arrows of [`arrows`] sit in the numbers' column. A line tall, it reads as a band across the code by its tint,
/// with what it folds said where the code starts.
fn fold_row(fold: &Fold, gutter: Pixels, view: &WeakEntity<FileDiff>, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    let lines = fold.old.end - fold.old.start;
    let start = fold.old.start;
    let arrows = arrows(fold).into_iter().map(|(id, icon, tooltip, opens)| {
        let view = view.clone();
        look::icon_button((id, start), look::ButtonKind::Borderless, look::ControlSize::Small, icon)
            .tooltip(tooltip)
            .on_click(move |_, _, cx| {
                let _ = view.update(cx, |t, cx| t.open(opens.clone(), cx));
            })
    });
    h_flex()
        .size_full()
        .items_center()
        .bg(colors.inset)
        .text_color(colors.text_muted)
        .child(h_flex().flex_none().w(gutter).justify_center().gap(BETWEEN_ARROWS).children(arrows))
        .child(div().typeset(look::Type::Detail).child(unchanged(lines)))
        .into_any_element()
}

/// A fold's arrows, each with what it says while the pointer is on it and the lines it opens. They open [`STEP`] lines
/// at a time, up from the change below or down from the change above, or all of them at once when there are no more
/// than that between two changes. A fold that can't open has none.
pub(super) fn arrows(fold: &Fold) -> Vec<(&'static str, IconName, String, Range<u32>)> {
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
    arrows
}

/// What a fold's row says of the lines in it.
pub(super) fn unchanged(lines: u32) -> String {
    format!("{} unchanged line{}", whole(lines), if lines == 1 { "" } else { "s" })
}

/// A fold's two arrows sit in the numbers' column, which side by side is a side's one column of numbers, so it's at
/// least as wide as both of them, apart.
pub(in super::super) fn gutter() -> Pixels {
    look::ControlSize::Small.height() * 2. + BETWEEN_ARROWS.size()
}
