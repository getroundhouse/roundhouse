//! One row holds both sides level in Split Diff, even when a comment only uses half of it.

use client_ui::diff::layout::Band;
use code_view::RowSpace;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Styled as _,
    TestSupportExt as _, WeakEntity, Window, div,
};
use look::{Lined as _, Space};
use protocol::model::{CommentRange, DiffSide};

use super::Comments;
use super::annotations::{comment_card, draft_card};

struct Placement {
    label: String,
    column: Option<DiffSide>,
    guide: Option<Pixels>,
}

impl Comments {
    pub(crate) fn card(
        band: &Band,
        room: RowSpace,
        view: WeakEntity<Self>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let Some(entity) = view.upgrade() else { return div().into_any_element() };
        let comments = entity.read(cx);
        let columns = comments.shown.as_ref().and_then(|s| s.columns.as_ref());
        let split = columns.is_some_and(|cols| cols.len() == 2);
        let half = split.then_some((room.width - look::EDGE) / 2.0);
        let gutter = room.gutter - super::control::button_width(columns.is_none()).size() / 2.0;
        match band {
            Band::Comment(id) => {
                let Some(comment) = comments.review.read(cx).comment(id).cloned() else {
                    return div().into_any_element();
                };
                let place = Placement::new(comment.line, comment.range, comment.side, half, window, cx);
                let card = comment_card(entity.read(cx), &comment, place.label.clone(), view, window, cx);
                place.row(ElementId::Name(format!("comment-band-{id}").into()), card, cx)
            }
            Band::Draft => {
                let Some(at) = comments.draft.as_ref().map(|d| &d.position) else { return div().into_any_element() };
                let (side, range) = (at.side, at.range);
                let mut place = Placement::new(at.line, range, side, half, window, cx);
                if range.is_some() {
                    let offset = match half {
                        Some(width) if side == DiffSide::New && place.column.is_none() => width + look::EDGE,
                        _ => Pixels::ZERO,
                    };
                    place.guide = Some(offset + gutter);
                }
                let comments = entity.read(cx);
                let Some(draft) = &comments.draft else { return div().into_any_element() };
                let card = draft_card(draft, comments, place.label.clone(), view.clone(), window, cx);
                let review = comments.review.read(cx);
                let card = if draft.compare(review)
                    && let Some(original) = draft.editing.as_ref().and_then(|id| review.comment(id))
                {
                    let saved = comment_card(comments, original, place.label.clone(), view, window, cx);
                    gpui_kit::component::v_flex().gap(Space::Medium).child(card).child(saved).into_any_element()
                } else {
                    card
                };
                place.row("comment-draft-band".into(), card, cx)
            }
            Band::Fold(_) => div().into_any_element(),
        }
    }
}

impl Placement {
    fn new(
        line: u32,
        range: Option<CommentRange>,
        side: DiffSide,
        column: Option<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let label = range.map_or_else(|| format!("Line {line}"), CommentRange::label);
        let full = Self { label, column: None, guide: None };
        let Some(width) = column else { return full };
        if range.is_some_and(|r| r.old.is_some() && r.new.is_some()) {
            return full;
        }
        let room = width - Space::Large.size() * 2.0;
        if client_ui::line_comment::footer_width(full.label.clone(), window, cx) <= room {
            return Self { column: Some(side), ..full };
        }
        let numbers = range.and_then(|r| r.new.or(r.old)).map_or_else(|| line.to_string(), |span| span.to_string());
        if client_ui::line_comment::footer_width(numbers.clone(), window, cx) <= room {
            return Self { label: numbers, column: Some(side), guide: None };
        }
        full
    }

    fn row(self, id: ElementId, card: AnyElement, cx: &App) -> AnyElement {
        let colors = look::colors(cx);
        let band = div()
            .id(id)
            .test_support()
            .relative()
            .w_full()
            .px(Space::Large)
            .pt(Space::Medium)
            .pb(Space::Small)
            .when_some(self.guide, |d, center| {
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .left(center - look::TAB_LINE / 2.0)
                        .w(look::TAB_LINE)
                        .h(Space::Medium)
                        .bg(colors.brand),
                )
            })
            .child(card);
        let row = div().size_full().bg(colors.pane);
        let Some(side) = self.column else { return row.child(band).into_any_element() };
        // Use the same two flex children and inside border as the editors, including at odd widths.
        let left = div().flex_1().min_w_0();
        let right = div().flex_1().min_w_0().line_left(cx);
        if side == DiffSide::Old {
            row.flex().child(left.child(band)).child(right)
        } else {
            row.flex().child(left).child(right.child(band))
        }
        .into_any_element()
    }
}
