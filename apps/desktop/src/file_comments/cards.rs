use client_ui::diff::layout::Band;
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, Styled as _, WeakEntity, Window, div};
use look::Typeset as _;

use super::Comments;
use super::annotations::{comment_card, draft_card};

impl Comments {
    pub(crate) fn card(band: &Band, view: WeakEntity<Self>, window: &Window, cx: &App) -> AnyElement {
        let Some(comments) = view.upgrade() else { return div().into_any_element() };
        let comments = comments.read(cx);
        let card = match band {
            Band::Comment(id) => match comments.review.read(cx).comment(id) {
                Some(comment) => comment_card(comment.clone(), label(comment.range, window, cx), view, window, cx),
                None => return div().into_any_element(),
            },
            Band::Draft => match &comments.draft {
                Some(draft) => draft_card(
                    &draft.editor,
                    &comments.links,
                    draft.editing.is_some(),
                    label(draft.position.range, window, cx),
                    view,
                    window,
                    cx,
                ),
                None => return div().into_any_element(),
            },
            Band::Fold(_) => return div().into_any_element(),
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
