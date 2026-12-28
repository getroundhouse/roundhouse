use client_core::chat_waits;
use client_transcript::Transcript;
use client_ui::LiveChip;
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, ElementId, Hsla, InteractiveElement as _, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, TestSupportExt as _, Window, div, px,
};
use look::{IconSizing as _, Typeset as _};
use protocol::client::chat_view::{PromptRefusal, Sending};
use protocol::model::{QueuedCompaction, QueuedPrompt};
use protocol::prompt::{ModelSelection, PromptFrom};
use protocol::short_text::one_line;

use crate::workspace_pane::{PaneEvent, WorkspacePane};

/// Room for a file's usual name, so a long one doesn't crowd out the prompt's text.
const CARRIED_MOST_WIDTH: f32 = 180.0;

#[derive(Clone, Copy)]
enum Row {
    /// The hub has it.
    Queued,
    /// The hub hasn't said it has it yet.
    Pending,
}

impl WorkspacePane {
    /// The chat's queue: what the hub has, then what's been queued from here that it hasn't answered for yet. One that
    /// doesn't move by itself says why.
    pub(in crate::workspace_pane) fn queue_card(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let session = self.session()?;
        let transcript = self.transcript().map(|t| t.read(cx));
        let view = transcript.and_then(Transcript::chat_view).cloned();
        let pending = self.linked.queueing(&session.id, view.as_deref());
        let queued: Vec<_> = view.as_deref().into_iter().flat_map(chat_waits::queued).collect();
        let lasting = transcript.is_some_and(Transcript::wait_lasts);
        if queued.is_empty() && pending.is_empty() {
            return None;
        }
        let editing = self.queue_edit.as_ref().filter(|edit| edit.session_id == session.id);
        let mut rows = Vec::with_capacity(queued.len() + pending.len());
        for prompt in queued {
            if let Some(edit) = editing.filter(|edit| edit.was.client_msg_id == prompt.client_msg_id) {
                let label = self.queue_label(prompt, window, cx);
                if edit.field.focused(window, cx) || edit.field.dictation.read(cx).is_dictating() {
                    self.queue_scroll.scroll_to_item(rows.len());
                }
                rows.push(self.editing_row(edit, label, window, cx));
            } else {
                rows.push(self.queued_row(prompt, Row::Queued, window, cx));
            }
        }
        rows.extend(pending.iter().map(|prompt| self.queued_row(prompt, Row::Pending, window, cx)));
        let agent = self.agent().map_or_else(|| "the agent".to_string(), |agent| agent.name);
        let held = view.and_then(|view| chat_waits::of_queue(&view, &agent, lasting)).map(SharedString::from);
        Some(client_ui::queued_prompts(rows, held, &self.queue_scroll, window, cx))
    }

    /// A pending prompt is faint and keeps its row once the hub has it. The person can edit prompts
    /// they wrote or another chat's agent wrote.
    fn queued_row(&self, prompt: &QueuedPrompt, row: Row, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let id = &prompt.client_msg_id;
        let group = SharedString::from(format!("queued-{id}"));
        let colors = look::colors(cx);
        // Muted, so they don't compete with the prompt's text.
        let (text, muted, lit) = match row {
            Row::Queued => (colors.text, colors.text_muted, colors.inset),
            Row::Pending => (colors.text_faint, colors.text_muted, colors.pane),
        };
        let model = self.queue_label(prompt, window, cx).map(|label| {
            label
                .overflow_hidden()
                .when(matches!(row, Row::Queued), |label| label.group_hover(group.clone(), |s| s.absolute().w_0()))
        });
        let buttons = match row {
            Row::Pending => None,
            Row::Queued => Some(queued_buttons(prompt, self.sending_queued(prompt, cx), group.clone(), cx)),
        };
        client_ui::queued_prompt_row(window)
            .relative()
            .id(ElementId::Name(group.clone()))
            .group(group.clone())
            .hover(move |style| style.bg(lit))
            .child(self.queued_content(prompt, text, muted, window, cx))
            .children(model)
            .children(buttons)
            .test_support()
            .into_any_element()
    }

    fn sending_queued(&self, prompt: &QueuedPrompt, cx: &Context<Self>) -> Sending {
        let Some((view, session)) = self.chat_view(cx).zip(self.session()) else { return Sending::Starts };
        match prompt.prompt.selection.as_deref() {
            Some(selection) => view.sending(selection),
            None => view.sending(&ModelSelection::execution(session)),
        }
    }

    fn queue_label(
        &self,
        prompt: &QueuedPrompt,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement + Styled + gpui_kit::InteractiveElement + use<>> {
        let choice = prompt.prompt.selection.as_deref()?;
        if *choice == self.session()?.composer_selection() {
            return None;
        }
        let label = self.queued_model(choice);
        let title = label.title();
        Some(
            label
                .queued(window, cx)
                .id(ElementId::Name(format!("queued-model-{}", prompt.client_msg_id).into()))
                .aria_label(title)
                .test_support()
                .max_w(gpui_kit::relative(0.45)),
        )
    }

    fn queued_content(
        &self,
        prompt: &QueuedPrompt,
        text: Hsla,
        muted: Hsla,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        match &prompt.from {
            PromptFrom::Session { session } if let Some(chip) = LiveChip::of_chat(self.shown.all(), session) => {
                let id = ElementId::Name(format!("queued-link/{}", prompt.client_msg_id).into());
                let pane = cx.weak_entity();
                let chip = chip.chip(id, move |target, cx| {
                    let _ = pane.update(cx, |_, cx| cx.emit(PaneEvent::GoTo(target)));
                });
                sent_line(prompt, chip.gives_way(), text, muted, window).into_any_element()
            }
            // The hub sends answers and a follow's news at once, so none of them waits here.
            PromptFrom::Person
            | PromptFrom::FreshContext
            | PromptFrom::QuestionReply { .. }
            | PromptFrom::ProposalResponse { .. }
            | PromptFrom::Follow { .. }
            | PromptFrom::Session { .. }
            | PromptFrom::Unknown => match &prompt.compaction {
                Some(compaction) => compaction_line(compaction, text, muted, window).into_any_element(),
                None => queued_line(prompt, text, muted, window).into_any_element(),
            },
        }
    }
}

/// Keep the full width for text until the pointer reaches this row.
fn queued_buttons(
    prompt: &QueuedPrompt,
    sending: Sending,
    group: SharedString,
    cx: &mut Context<WorkspacePane>,
) -> impl IntoElement + use<> {
    let id = &prompt.client_msg_id;
    let button = |name: &str, icon: IconName, tooltip: SharedString| {
        look::icon_button(
            ElementId::Name(format!("{name}-queued-{id}").into()),
            look::ButtonKind::Quiet,
            look::ControlSize::Small,
            icon,
        )
        .tooltip(tooltip)
    };
    let (edit, remove) =
        (button("edit", IconName::Pencil, "Edit".into()), button("remove", IconName::Trash, "Remove".into()));
    let (to_edit, to_remove, to_send) = (prompt.clone(), id.clone(), id.clone());
    let edit = edit.on_click(cx.listener(move |t, _, window, cx| t.edit_queued(&to_edit, window, cx)));
    let remove = remove.on_click(cx.listener(move |t, _, _, cx| t.unqueue(to_remove.clone(), cx)));
    let refused = matches!(sending, Sending::Refused(_));
    let hint = match sending {
        Sending::Joins => "Steer".into(),
        Sending::Starts => "Send now".into(),
        Sending::Waits => "Send next".into(),
        Sending::Refused(PromptRefusal::AgentBusy) => "Can’t switch agents until the chat is idle".into(),
        Sending::Refused(why) => why.to_string().into(),
    };
    let send = button("send", IconName::ArrowUp, hint)
        .off(refused)
        .on_click(cx.listener(move |t, _, _, cx| t.send_queued_now(to_send.clone(), cx)));
    let buttons = h_flex()
        .gap(look::Space::XSmall)
        .invisible()
        .group_hover(group.clone(), Styled::visible)
        .when(prompt.from.is_written(), |b| b.child(edit))
        .child(remove)
        .child(send);
    // GPUI paints by where the pointer is, but lays out by where it last moved. When a row arrives under a still
    // pointer, no width keeps its buttons from painting over the text before they have room.
    div()
        .id("queue-actions")
        .flex_none()
        .absolute()
        .w_0()
        .overflow_hidden()
        .group_hover(group, |s| s.relative().w_auto())
        .child(buttons)
}

/// Has the mark the chat's compaction rule has.
fn compaction_line(compaction: &QueuedCompaction, text: Hsla, muted: Hsla, window: &Window) -> impl IntoElement {
    let keeping = compaction.keeping.as_ref().map(|keeping| format!("\u{201C}{keeping}\u{201D}"));
    h_flex()
        .flex_1()
        .min_w_0()
        .gap(look::Space::Small)
        .items_center()
        .typeset(look::Type::Body, window)
        .child(
            Icon::new(client_transcript::COMPACTION_ICON)
                .sized(look::IconSize::Regular, window)
                .flex_none()
                .text_color(muted),
        )
        .child(div().flex_none().text_color(text).child("Compact"))
        .children(keeping.map(|keeping| div().min_w_0().truncate().text_color(muted).child(keeping)))
}

/// Says a prompt another chat's agent wrote as its bubble in the chat will once it's sent: From, that chat's `chip`,
/// which gives way to a long title as in the bubble, then its line. One whose chat this client doesn't hold is said as
/// the person's.
fn sent_line(prompt: &QueuedPrompt, chip: look::Chip, text: Hsla, muted: Hsla, window: &Window) -> impl IntoElement {
    let line = one_line(&prompt.prompt.text, usize::MAX);
    h_flex()
        .flex_1()
        .min_w_0()
        .gap(look::Space::Small)
        .items_center()
        .typeset(look::Type::Body, window)
        .child(div().flex_none().text_color(muted).child("From"))
        .child(chip)
        .when(!line.is_empty(), |row| row.child(div().min_w_0().text_color(text).truncate().child(line)))
        .children(carried(prompt, muted, window))
}

/// Edit shows all of it. A prompt of only files has no line.
fn queued_line(prompt: &QueuedPrompt, text: Hsla, muted: Hsla, window: &Window) -> impl IntoElement {
    let line = one_line(&prompt.prompt.text, usize::MAX);
    h_flex()
        .flex_1()
        .min_w_0()
        .gap(look::Space::Small)
        .items_center()
        .when(!line.is_empty(), |row| {
            row.child(div().min_w_0().typeset(look::Type::Body, window).text_color(text).truncate().child(line))
        })
        .children(carried(prompt, muted, window))
}

/// Keep a file-only prompt identifiable even in a narrow queue.
fn carried(prompt: &QueuedPrompt, muted: Hsla, window: &Window) -> Option<impl IntoElement + use<>> {
    let label = match prompt.prompt.files.as_slice() {
        [] => return None,
        [only] => only.name.clone(),
        several => format!("{} files", several.len()),
    };
    let compact = !prompt.prompt.text.is_empty();
    Some(
        h_flex()
            .id(ElementId::Name(format!("queued-files-{}", prompt.client_msg_id).into()))
            .test_support()
            .aria_label(label.clone())
            .min_w_0()
            .max_w(px(CARRIED_MOST_WIDTH))
            .gap(look::Space::XSmall)
            .typeset(look::Type::Detail, window)
            .text_color(muted)
            .child(Icon::new(IconName::Paperclip).sized(look::IconSize::Regular, window).flex_none())
            .when(!compact, |row| row.child(div().min_w_0().truncate().child(label)))
            .when(compact, Styled::flex_none),
    )
}
