use client_ui::LiveChip;
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Div, InteractiveElement as _, IntoElement, ParentElement, StatefulInteractiveElement as _, Styled,
    TestSupportExt as _, Window, div, relative,
};
use look::{IconSizing as _, RightClickMenu as _, Shaped as _, Typeset as _};
use protocol::model::Seq;

use super::around::Standing;
use super::line::prompt_note;
use super::{Shared, from_blocks, row};
use crate::attachments::{self, Carried};
use crate::find::{FindLook, Part};
use crate::item_key::ItemKey;
use crate::texts::{TextAt, Written};

/// As a share of the column. What was asked sits at the right, so it stands apart from the agent's work, which starts
/// at the left.
const WIDEST_SHARE: f32 = 0.8;

const GROUP: &str = "prompt";

/// A prompt, drawn at the end of the chat while the agent hasn't read it, and then in the row of the event that settled
/// it.
#[derive(Clone, Copy)]
pub(super) struct Prompt<'a> {
    pub(super) text: &'a str,
    pub(super) spoken: bool,
    pub(super) find: &'a FindLook,
    pub(super) at: TextAt,
    /// The chip of the chat whose agent wrote it, when another chat's did and this client holds that chat. One whose
    /// chat it doesn't hold is drawn as the person's.
    pub(super) sent_by: Option<&'a LiveChip>,
}

/// `recorded` is `None` until the hub has saved it, and otherwise says where it stands, and which prompt the person can
/// send again. It's faint until the agent has it, so one sent mid-turn reads as not yet seen until the agent takes it.
pub(super) fn prompt_bubble(
    key: &ItemKey,
    text: Prompt,
    carried: &[Carried],
    recorded: Option<(&Standing, Option<Seq>)>,
    shared: &Shared,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let Prompt { text, spoken, find, at, sent_by: sender } = text;
    let typed = !text.trim().is_empty();
    let faint = recorded.is_none_or(|(standing, _)| standing.faint());
    let files = recorded.and(shared.selection.file_links.as_ref());
    let copy = typed.then(|| copy_button(key, text, window, cx)).flatten();
    let bubble = bubble(cx)
        .id(key.element("bubble"))
        .when(faint, |d| d.opacity(0.6))
        .when_some(sender, |d, sender| {
            let chip = shared.chip(sender, key.element("sender"));
            let line =
                sent_by(chip, window, cx).id(key.element("sent-by")).aria_label(format!("From {}", sender.name()));
            outlined(d, cx).child(line.test_support())
        })
        .children(attachments::view(carried, files, window, cx))
        .when(typed, |d| {
            // Drawn from the kit's blocks, and selected by the transcript, from when it's sent.
            let id = (key.clone(), Part::Prompt);
            let text = from_blocks(
                &Written::found(at, &id, find, text),
                crate::texts::Draws::prompt(&shared.references, at.of),
                shared,
            );
            if spoken { d.child(said_out_loud(text, window, cx)) } else { d.child(text) }
        })
        .test_support();
    let bubble =
        if typed { bubble.copied_by_a_long_press(text.to_string(), window) } else { bubble.into_any_element() };
    let bubble = narrowed(bubble).children(copy);
    // The row, so the button stays while the pointer moves from the bubble onto it.
    prompt_row()
        .id(key.element("prompt-row"))
        .group(GROUP)
        .child(bubble)
        .children(recorded.and_then(|(standing, resend)| under(key, standing, resend, shared, window, cx)))
        .test_support()
        .into_any_element()
}

fn under(
    key: &ItemKey,
    standing: &Standing,
    resend: Option<Seq>,
    shared: &Shared,
    window: &Window,
    cx: &App,
) -> Option<impl IntoElement> {
    let note = prompt_note(key.element("prompt-note"), standing.note("This never reached the agent.")?, window, cx);
    let resend = resend.filter(|_| standing.can_resend()).map(|seq| {
        let this = shared.this.clone();
        look::button(key.element("resend"), look::ButtonKind::Borderless, look::ControlSize::Small, "Edit and resend")
            .on_click(move |_, _, cx| {
                let _ = this.update(cx, |t, cx| t.give_back(seq, cx));
            })
    });
    Some(h_flex().gap(look::Space::Small).items_center().child(note).children(resend))
}

/// What a prompt's text and what it carries are set in.
pub(crate) fn bubble(cx: &App) -> Div {
    v_flex()
        .gap(look::Space::Medium)
        .px(look::Space::Large)
        .py(look::Space::Medium)
        .corners(look::Corner::Card)
        .bg(look::surfaces(cx).prompt)
}

/// What a prompt another chat's agent wrote is set in: a bubble with an edge and no fill, so it reads apart from the
/// person's.
pub(crate) fn outlined<E: Styled>(bubble: E, cx: &App) -> E {
    bubble.bg(gpui_kit::transparent_black()).border(look::EDGE).border_color(look::colors(cx).control_edge)
}

/// A prompt another chat's agent wrote starts with this line, at the bubble's right: From, then `chip`, that chat's,
/// which gives way in a bubble too narrow for its title.
pub(crate) fn sent_by(chip: look::Chip, window: &Window, cx: &App) -> Div {
    let from =
        div().flex_none().typeset(look::Type::Detail, window).text_color(look::colors(cx).text_faint).child("From");
    h_flex().min_w_0().gap(look::Space::Small).items_center().justify_end().child(from).child(chip.gives_way())
}

/// No wider than most of the column.
pub(crate) fn narrowed(bubble: impl IntoElement) -> Div {
    v_flex().relative().max_w(relative(WIDEST_SHARE)).child(bubble)
}

/// A prompt's row, which holds it at the column's right.
pub(crate) fn prompt_row() -> Div {
    row().items_end()
}

fn said_out_loud(text: AnyElement, window: &Window, cx: &App) -> impl IntoElement {
    let microphone =
        Icon::new(IconName::Mic).sized(look::IconSize::Regular, window).text_color(look::colors(cx).text_muted);
    // A line's height, so the microphone is centred on the first line.
    let first_line = div().flex().items_center().child(div().w_0().child("\u{a0}")).child(microphone);
    h_flex().items_start().gap(look::Space::Small).child(first_line).child(div().flex_1().min_w_0().child(text))
}

/// One small step above the bubble's corner, so the whole hit target clears the following row. Anchored to the bubble,
/// so a note below a prompt the agent dropped doesn't move it, and showing while the row or the button is under the
/// pointer, so the half past the row's edge is usable too.
fn copy_button(key: &ItemKey, text: &str, window: &Window, cx: &App) -> Option<impl IntoElement> {
    let (id, text) = (key.element("copy-prompt"), text.to_string());
    let copy = look::copy_button_shown_while_over(GROUP, id, text, "Copy prompt", window, cx)?;
    let half = look::ControlSize::Small.height(window) / 2.0;
    Some(div().absolute().right(-half).bottom(look::Space::XSmall).h_0().flex().items_center().child(copy))
}
