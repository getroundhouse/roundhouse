//! A comment keeps its words in the same place as it goes from a draft to a saved note and back.

use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AvailableSpace, Div, ElementId, IntoElement, ParentElement as _, Pixels, Styled as _, Window, div, size,
};
use look::{Button, ButtonKind, ControlSize, Corner, EDGE, KeyKind, Shaped as _, Space, Type, Typeset as _};

pub const CORNER: Corner = Corner::Card;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum State {
    Focused,
    Unfocused,
    Saved,
}

pub fn frame(state: State, words: Div, lines: String, actions: impl IntoElement, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let edge = match state {
        State::Focused => look::surfaces(cx).field_focus,
        State::Unfocused => colors.control_edge,
        State::Saved => colors.inset,
    };
    let range =
        div().typeset(Type::Detail, window).text_color(colors.text_muted).flex_1().min_w_0().truncate().child(lines);
    v_flex()
        .w_full()
        .typeset(Type::Body, window)
        .text_color(colors.text)
        .corners(CORNER)
        .border(EDGE)
        .border_color(edge)
        .bg(colors.inset)
        .pt(Space::Large)
        .pl(Space::Large)
        .pr(Space::Medium)
        .pb(if state == State::Saved { Space::Small } else { Space::Medium })
        .gap(Space::Small)
        .child(words)
        .child(h_flex().gap(Space::XSmall).child(range).child(actions))
}

pub fn draft_buttons(editing: bool, focused: bool) -> (Button, Button) {
    let size = ControlSize::Regular;
    let cancel = look::button("cancel-comment", ButtonKind::Quiet, size, "Cancel");
    let save = look::button("save-comment", ButtonKind::Main, size, if editing { "Save" } else { "Comment" })
        .when(focused, |b| b.after(look::key(KeyKind::Plain, "enter")));
    (cancel, save)
}

pub fn draft_actions(cancel: Button, save: Button) -> Div {
    h_flex().gap(Space::Small).child(cancel).child(save)
}

pub fn saved_buttons(add: impl Into<ElementId>, more: impl Into<ElementId>) -> (Button, Button) {
    let size = ControlSize::Small;
    let add = look::button(add, ButtonKind::Borderless, size, "Add to chat").icon(IconName::MessageSquarePlus);
    let more = look::icon_button(more, ButtonKind::Quiet, size, IconName::Ellipsis)
        .accessibility_label("Comment actions")
        .tooltip("Comment actions");
    (add, more)
}

/// Reserve the longest footer even after saving, so the note and its editor always fit on the same side.
pub fn footer_width(lines: String, window: &mut Window, cx: &mut App) -> Pixels {
    let (cancel, save) = draft_buttons(false, true);
    let mut row = h_flex()
        .gap(Space::XSmall)
        .child(div().typeset(Type::Detail, window).child(lines))
        .child(draft_actions(cancel, save))
        .into_any_element();
    let room = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
    row.layout_as_root(room, window, cx).width + Space::Large.size() + Space::Medium.size() + EDGE * 2.0
}
