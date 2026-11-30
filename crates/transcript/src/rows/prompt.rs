//! What a prompt looks like: what was typed, the files it carries, and whether the agent has it yet.

use client_core::session_log::PromptState;
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, InteractiveElement as _, IntoElement, ParentElement, Styled, TestSupportExt as _, div, relative,
};
use look::{IconSizing as _, RightClickMenu as _, Shaped as _, Typeset as _};

use super::{Shared, from_blocks, row};
use crate::attachments::{self, Carried};
use crate::find::{FindLook, Part};
use crate::item_key::ItemKey;
use crate::texts::{TextAt, Written};

/// The widest a prompt is, as a share of the column. What was asked sits at the right, as wide as it needs, so it
/// stands apart from the agent's work, which starts at the left.
const WIDEST_SHARE: f32 = 0.8;

/// What's hovered to show the button that copies a prompt: the prompt's row.
const GROUP: &str = "prompt";

/// What a prompt says, what's being found in it, and where it's drawn: at the end of the chat while the agent hasn't
/// read it, and then in the row of the event that settled it, where the agent took it or dropped it.
#[derive(Clone, Copy)]
pub(super) struct Prompt<'a> {
    pub(super) text: &'a str,
    /// Whether it was said out loud, in conversation mode, rather than typed.
    pub(super) spoken: bool,
    pub(super) find: &'a FindLook,
    pub(super) at: TextAt,
}

/// What was sent, on a bubble at the right of the column, with the files it carries above its text, in the order the
/// agent was given them, and a microphone at its text's start if it was said out loud, and where the agent has it once
/// it's recorded, `state`, which is `None` while it's being sent. It's faint until the agent has it, so one sent
/// mid-turn reads as not yet seen until the agent takes it, and one the agent never took says so. While it's hovered,
/// a button over the bubble's lower right corner copies what it says.
pub(super) fn prompt_bubble(
    key: &ItemKey,
    text: Prompt,
    carried: &[Carried],
    state: Option<PromptState>,
    shared: &Shared,
    cx: &App,
) -> AnyElement {
    let colors = look::colors(cx);
    let Prompt { text, spoken, find, at } = text;
    let typed = !text.trim().is_empty();
    let faint = state != Some(PromptState::Taken);
    let dropped = state == Some(PromptState::Dropped);
    let copy = typed.then(|| copy_button(key, text, cx)).flatten();
    let bubble = v_flex()
        .id(key.element("bubble"))
        .gap(look::Space::Medium)
        .px(look::Space::Large)
        .py(look::Space::Medium)
        .corners(look::Corner::Control)
        .bg(colors.prompt)
        .when(faint, |d| d.opacity(0.6))
        .children(attachments::view(carried, cx))
        .when(typed, |d| {
            // Drawn from the kit's blocks, and selected by the transcript, from when it's sent.
            let id = (key.clone(), Part::Prompt);
            let text = from_blocks(&Written::found(at, &id, find, text), crate::texts::Draws::default(), shared);
            if spoken { d.child(said_out_loud(text, cx)) } else { d.child(text) }
        })
        .test_support();
    let bubble = if typed { bubble.copied_by_a_long_press(text.to_string(), cx) } else { bubble.into_any_element() };
    let bubble = v_flex().relative().max_w(relative(WIDEST_SHARE)).child(bubble).children(copy);
    // The row, so the button stays while the pointer moves from the bubble onto it.
    row()
        .id(key.element("prompt-row"))
        .group(GROUP)
        .items_end()
        .child(bubble)
        .when(dropped, |d| {
            d.child(
                div()
                    .typeset(look::Type::Detail)
                    .text_color(colors.text_faint)
                    .child("The agent stopped before it read this, so it never got it."),
            )
        })
        .test_support()
        .into_any_element()
}

/// `text`, after a microphone centred on its first line, which says it was said out loud.
fn said_out_loud(text: AnyElement, cx: &App) -> impl IntoElement {
    let microphone = Icon::new(IconName::Mic).sized(look::IconSize::Regular).text_color(look::colors(cx).text_muted);
    // A line's height, so the microphone is centred on the first line.
    let first_line = div().flex().items_center().child(div().w_0().child("\u{a0}")).child(microphone);
    h_flex().items_start().gap(look::Space::Small).child(first_line).child(div().flex_1().min_w_0().child(text))
}

/// A cutout over the bubble's corner, one small step above it, so the whole hit target clears the following row.
/// Anchored to the bubble, so a note below a prompt the agent dropped doesn't move the button away from it. It shows
/// while the row or the button is under the pointer, so the half of the hit target past the row's right edge is
/// usable too, and under touch there's none.
fn copy_button(key: &ItemKey, text: &str, cx: &App) -> Option<impl IntoElement> {
    let copy =
        look::copy_button_shown_while_over(GROUP, key.element("copy-prompt"), text.to_string(), "Copy prompt", cx)?;
    let half = look::ControlSize::Small.height() / 2.;
    Some(div().absolute().right(-half).bottom(look::Space::XSmall).h_0().flex().items_center().child(copy))
}
