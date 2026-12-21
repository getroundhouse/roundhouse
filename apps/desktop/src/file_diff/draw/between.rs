use gpui_kit::component::{IconName, h_flex};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, Pixels, Styled as _, WeakEntity, Window, div};
use look::Typeset as _;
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
    window: &Window,
    cx: &App,
) -> AnyElement {
    let Some(diff) = view.upgrade() else { return div().into_any_element() };
    let diff = diff.read(cx);
    let card = match band {
        Some(Band::Fold(fold)) => return fold_row(fold, gutter, &view, window, cx),
        Some(Band::Comment(id)) => match diff.review.read(cx).comments.iter().find(|comment| &comment.id == id) {
            Some(comment) => comment_card(comment.clone(), label(comment.range, window, cx), view, window, cx),
            None => return div().into_any_element(),
        },
        Some(Band::Draft) => match &diff.draft {
            Some(draft) => draft_card(
                &draft.editor,
                &diff.links,
                draft.editing.is_some(),
                label(draft.position.range, window, cx),
                view,
                window,
                cx,
            ),
            None => return div().into_any_element(),
        },
        None => return div().into_any_element(),
    };
    // The rows kept for a card are whole lines, so its band fills what's left of them below it. Its text has the
    // code's line height, as it had among the lines, so a card of a line of text and its buttons is whole lines.
    div()
        .size_full()
        .line_height(look::CodeLines::File.height(window))
        .bg(look::colors(cx).raised)
        .child(card)
        .into_any_element()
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

fn label(range: Option<protocol::model::CommentRange>, window: &Window, cx: &App) -> Option<AnyElement> {
    Some(
        div()
            .flex_1()
            .min_w_0()
            .truncate()
            .typeset(look::Type::Detail, window)
            .text_color(look::colors(cx).text_muted)
            .child(range?.label())
            .into_any_element(),
    )
}
