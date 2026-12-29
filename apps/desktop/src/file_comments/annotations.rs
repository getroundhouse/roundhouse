//! File and Diff supply the same editor and actions to a comment.

use client_ui::line_comment::{self, State};
use gpui_kit::assets::IconName;
use gpui_kit::component::{Size, h_flex, v_flex};
use gpui_kit::{
    Anchor, AnyElement, App, Div, ElementId, Focusable as _, InteractiveElement as _, IntoElement, ParentElement as _,
    Styled as _, TestSupportExt as _, WeakEntity, Window, div, px,
};
use look::{Space, Type, Typeset as _};
use protocol::model::DiffComment;

use super::{Comments, Draft};

/// Limit the length of a line of prose while leaving the footer the full width of the pane.
const WIDTH: f32 = 720.0;

pub(super) fn draft_card(
    draft: &Draft,
    comments: &Comments,
    label: String,
    view: WeakEntity<Comments>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let review = comments.review.read(cx);
    let editor = &draft.editor;
    let dictation = &editor.dictation;
    let focused = !draft.pending() && editor.input.focus_handle(cx).is_focused(window);
    let appearance = if focused { State::Focused } else { State::Unfocused };
    let actions = match dictation_ui::Field::controls(dictation, look::ControlSize::Regular, window, cx) {
        Some(controls) => div().child(controls).into_any_element(),
        None if draft.pending() => line_comment::saving().into_any_element(),
        None => draft_actions(draft, focused, draft.changed(review), view, cx).into_any_element(),
    };
    // The textarea supplies its own padding. Keep typed, dictated and saved words at the same inset.
    let text = v_flex()
        .max_w(px(WIDTH))
        .child(
            div().mx(-Size::Medium.input_px()).my(-Size::Medium.input_py()).child(
                editor
                    .textarea(&comments.links, window, cx)
                    .readonly(draft.pending())
                    .typeset(Type::Body, window)
                    .line_height(Type::Body.default_lines(window).floor()),
            ),
        )
        .children(dictation.read(cx).live_line(window, cx).map(|line| line.mt(Space::Small)));
    let text = text.children(draft.note(review).map(|note| div().mt(Space::Small).child(note)));
    let frame = line_comment::frame(appearance, text, label, actions, window, cx)
        .relative()
        .child(dictation.read(cx).edge(line_comment::CORNER))
        .id("comment-draft")
        .test_support();
    dictation_ui::Field::keys(frame, dictation).into_any_element()
}

fn draft_actions(draft: &Draft, focused: bool, changed: bool, view: WeakEntity<Comments>, cx: &App) -> Div {
    let (cancel, save) = line_comment::draft_buttons(draft.editing.is_some(), focused);
    let empty = draft.editor.text(cx).trim().is_empty();
    let cancel_view = view.clone();
    line_comment::draft_actions(
        cancel.on_click(move |_, window, cx| {
            let _ = cancel_view.update(cx, |t, cx| t.cancel_draft(window, cx));
        }),
        save.off(empty || changed).on_click(move |_, window, cx| {
            let _ = view.update(cx, |t, cx| t.save_draft(window, cx));
        }),
    )
}

pub(super) fn comment_card(
    comments: &Comments,
    comment: &DiffComment,
    label: String,
    view: WeakEntity<Comments>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let id = comment.id.clone();
    let named = |action: &str| ElementId::Name(format!("{action}-{id}").into());
    let (add, more) = line_comment::saved_buttons(named("add-to-chat"), named("comment-actions"));
    let (add_view, add_id) = (view.clone(), id.clone());
    let add = add.on_click(move |_, _, cx| {
        let _ = add_view.update(cx, |t, cx| t.add_to_chat(&add_id, cx));
    });
    let menu = more.menu(Anchor::TopRight, move |menu, _, _| {
        let (edit, to_edit) = (view.clone(), id.clone());
        let (delete, to_delete) = (view.clone(), id.clone());
        menu.row(look::menu_row("Edit").icon(IconName::Pencil).on_choose(move |window, cx| {
            let _ = edit.update(cx, |t, cx| t.edit_comment(&to_edit, window, cx));
        }))
        .separator()
        .row(look::menu_row("Delete").icon(IconName::Trash).removes().on_choose(move |_, cx| {
            let _ = delete.update(cx, |t, cx| t.delete_comment(to_delete.clone(), cx));
        }))
    });
    let hint = comments.hint(&super::saving::Blocked::Edit(comment.id.clone()), cx);
    let menu = div().relative().child(menu).children(hint);
    let actions = h_flex().gap(Space::XSmall).child(add).child(menu);
    let text = div().max_w(px(WIDTH)).child(comment.text.clone());
    line_comment::frame(State::Saved, text, label, actions, window, cx).into_any_element()
}
