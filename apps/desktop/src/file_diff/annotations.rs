//! A comment and the box for writing one share a band and a column of the same width, so a comment stays where it was
//! written once it's saved.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Div, ElementId, InteractiveElement as _, IntoElement, ParentElement, Styled, TestSupportExt as _,
    WeakEntity, Window, div, px,
};
use look::{Shaped as _, Typeset as _};
use protocol::model::DiffComment;

use super::FileDiff;

/// Wide enough to write a sentence or two on one line, and no wider, so a long one still reads easily.
const WIDTH: f32 = 720.0;

/// Less space goes below than above, as the buttons there carry their own space, and the eye measures from their
/// labels. Named, so a test can find how tall it is.
fn band(id: impl Into<ElementId>, column: Div, window: &Window, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    div()
        .id(id)
        .test_support()
        .w_full()
        .px(look::Space::XLarge)
        .pt(look::Space::XLarge)
        .pb(look::Space::Large)
        .bg(colors.raised)
        .typeset(look::Type::Body, window)
        .child(column.w_full().max_w(px(WIDTH)).gap(look::Space::Medium))
        .into_any_element()
}

fn actions(leading: Option<AnyElement>) -> Div {
    h_flex().w_full().justify_end().gap(look::Space::Small).children(leading)
}

/// A thin copper edge the whole time, rather than a ring that comes and goes with focus, so it's clear where the
/// comment goes.
pub(super) fn draft_card(
    editor: &client_ui::MessageEditor,
    links: &client_ui::references::Links<()>,
    editing: bool,
    leading: Option<AnyElement>,
    view: WeakEntity<FileDiff>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let colors = look::colors(cx);
    let dictation = &editor.dictation;
    let empty = editor.text(cx).trim().is_empty();
    let (cancel, save) = (view.clone(), view);
    // Named, as the lines it's among are an editor too.
    let field = div()
        .id("comment-draft")
        .test_support()
        .w_full()
        .p(look::Space::XSmall)
        .corners(look::Corner::Control)
        .border(look::EDGE)
        .border_color(look::Strength::XStrong.of(colors.brand))
        .bg(colors.pane)
        .relative()
        .child(editor.textarea(links, window, cx))
        .children(
            dictation.read(cx).live_line(window, cx).map(|line| line.px(look::Space::Small).pb(look::Space::Small)),
        )
        .child(dictation.read(cx).edge());
    let actions = actions(leading)
        .child(
            look::button("cancel-comment", look::ButtonKind::Borderless, look::ControlSize::Regular, "Cancel")
                .on_click(move |_, window, cx| {
                    let _ = cancel.update(cx, |t, cx| t.cancel_draft(window, cx));
                }),
        )
        .child(
            look::button(
                "save-comment",
                look::ButtonKind::Main,
                look::ControlSize::Regular,
                if editing { "Save" } else { "Comment" },
            )
            .after(look::key(look::KeyKind::Plain, "enter"))
            .off(empty)
            .on_click(move |_, window, cx| {
                let _ = save.update(cx, |t, cx| t.save_draft(window, cx));
            }),
        );
    let actions = match dictation_ui::Field::controls(dictation, look::ControlSize::Regular, window, cx) {
        Some(controls) => controls.into_any_element(),
        None => actions.into_any_element(),
    };
    band("comment-draft-band", dictation_ui::Field::keys(v_flex().child(field).child(actions), dictation), window, cx)
}

pub(super) fn comment_card(
    comment: DiffComment,
    leading: Option<AnyElement>,
    view: WeakEntity<FileDiff>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let id = comment.id.clone();
    let named = |action: &str| ElementId::Name(format!("{action}-{id}").into());
    let (edit, delete, add) = (view.clone(), view.clone(), view);
    let (to_edit, to_delete, to_add) = (id.clone(), id.clone(), id.clone());
    let actions = actions(leading)
        .child(
            look::button(named("edit"), look::ButtonKind::Borderless, look::ControlSize::Regular, "Edit")
                .icon(Lucide::Pencil)
                .on_click(move |_, window, cx| {
                    let _ = edit.update(cx, |t, cx| t.edit_comment(&to_edit, window, cx));
                }),
        )
        .child(
            look::button(named("delete"), look::ButtonKind::Borderless, look::ControlSize::Regular, "Delete")
                .icon(Lucide::Trash)
                .on_click(move |_, _, cx| {
                    let _ = delete.update(cx, |t, cx| t.delete_comment(to_delete.clone(), cx));
                }),
        )
        // Outlined, as it opens the chat, with the comment in its composer.
        .child(
            look::button(named("add-to-chat"), look::ButtonKind::Outlined, look::ControlSize::Regular, "Add to chat")
                .icon(Lucide::MessageSquarePlus)
                .on_click(move |_, _, cx| {
                    let _ = add.update(cx, |t, cx| t.add_to_chat(&to_add, cx));
                }),
        );
    band(
        named("comment-band"),
        v_flex().child(div().px(look::Space::XSmall).child(comment.text)).child(actions),
        window,
        cx,
    )
}
