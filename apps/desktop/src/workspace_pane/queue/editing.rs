use client_core::refusals::worded;
use client_core::{FileToSend, NotTaken, Written};
use client_ui::{Composer, MessageEditor, MessageOptions};
use gpui_kit::component::input::{Escape, InputEvent};
use gpui_kit::component::{Size, h_flex};
use gpui_kit::{
    AnyElement, Context, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, Styled,
    TestSupportExt as _, Window, div,
};
use look::{ControlSize, Space};
use protocol::client::prompts::PromptsClient;
use protocol::model::{ChatId, ClientMessageId, QueuedPrompt};
use protocol::prompt::{Prompt, says_or_carries};

use super::super::composer::Hub;
use super::super::{PaneEvent, WorkspacePane};

pub(in super::super) struct Editing {
    pub(in super::super) chat_id: ChatId,
    /// The prompt this edit started from. A queue refresh must never advance its revision.
    pub(in super::super) was: QueuedPrompt,
    pub(in super::super) field: MessageEditor,
    /// A different edit in this chat can have a recording left over when it was discarded.
    dictated_in: Option<dictation_ui::Within>,
    saving: Option<String>,
}

impl WorkspacePane {
    pub(in super::super) fn queue_prompt(&self, chat_id: ChatId, prompt: Prompt<FileToSend>, cx: &mut Context<Self>) {
        let queueing = self.linked.start_queueing(&chat_id, Written::new(prompt));
        cx.spawn(async move |this, cx| {
            let queued = queueing.recv().await;
            let _ = this.update(cx, |t, cx| {
                if let Err(NotTaken { error, prompt }) = queued {
                    t.give_back(Some(&chat_id), prompt, cx);
                    cx.emit(PaneEvent::Error(error.couldnt("queue that")));
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Sends a queued prompt as a fresh one would go, ahead of the rest of the queue.
    pub fn send_queued_now(&mut self, client_msg_id: ClientMessageId, cx: &mut Context<Self>) {
        let Some(chat_id) = self.active.clone() else { return };
        let sending = self.linked.send(|api: PromptsClient| api.send_now(chat_id, client_msg_id));
        cx.spawn(async move |this, cx| {
            if let Err(why) = worded("send that", sending.await) {
                let _ = this.update(cx, |_, cx| cx.emit(PaneEvent::Error(why)));
            }
        })
        .detach();
    }

    pub(in super::super) fn cannot_queue_goal(&self, text: &str, cx: &mut Context<Self>) -> bool {
        let goal = client_core::goals::objective(text).is_some()
            && self.controls().is_some_and(|s| self.shown.all().offers_goals(s));
        if goal {
            cx.emit(PaneEvent::Error("Send the goal directly. Only prompts can be queued.".into()));
        }
        goal
    }

    pub fn unqueue(&mut self, client_msg_id: ClientMessageId, cx: &mut Context<Self>) {
        let Some(chat_id) = self.active.clone() else { return };
        let removing = self.linked.send(|api: PromptsClient| api.withdraw(chat_id, client_msg_id));
        cx.spawn(async move |this, cx| {
            if let Err(why) = worded("take that out of the queue", removing.await) {
                let _ = this.update(cx, |_, cx| cx.emit(PaneEvent::Error(why)));
            }
        })
        .detach();
    }

    pub(super) fn edit_queued(
        &mut self,
        id: &ClientMessageId,
        revision: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(chat_id) = self.active.clone() else { return };
        let Some(queue) = &mut self.reads.queue else { return };
        queue.opening = None;
        let read = self.linked.read_queued(chat_id.clone(), id.clone(), revision);
        queue.opening = Some(cx.spawn_in(window, async move |this, cx| {
            let answer = read.recv().await;
            let _ = this.update_in(cx, |pane, window, cx| {
                if pane.active.as_ref() != Some(&chat_id) {
                    return;
                }
                match answer {
                    Ok(prompt)
                        if pane
                            .queued()
                            .iter()
                            .any(|row| row.client_msg_id == prompt.client_msg_id && row.revision == revision) =>
                    {
                        pane.open_edit(chat_id, prompt, window, cx);
                    }
                    Ok(_) | Err(client_core::ClientError::Rpc(rrpc::Error::Expired)) => {
                        cx.emit(PaneEvent::Error("That prompt changed or left the queue.".into()));
                    }
                    Err(error) => cx.emit(PaneEvent::Error(client_core::refusals::couldnt("edit that prompt", &error))),
                }
            });
        }));
    }

    fn open_edit(&mut self, chat_id: ChatId, queued: QueuedPrompt, window: &mut Window, cx: &mut Context<Self>) {
        let changed =
            |this: &mut Self, _: &_, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>| match event {
                InputEvent::PressEnter { shift: false, .. } => this.save_edit(window, cx),
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { shift: true, .. } | InputEvent::Focus | InputEvent::Blur => {}
            };
        // A strip of files takes about two lines in the scrolling tray. Keep the actions in reach.
        let lines = if queued.prompt.files.is_empty() { 6 } else { 4 };
        let options = MessageOptions::new(dictation_ui::Place::QueuedPrompt, "", 1..=lines);
        let field = MessageEditor::new(options, Self::queued_about, Self::queued_dictation, changed, window, cx);
        field.restore(queued.prompt.text.clone(), 0, window, cx);
        field.input.update(cx, |input, cx| input.focus(window, cx));
        self.queue_edit = Some(Editing { chat_id, was: queued, field, dictated_in: None, saving: None });
        cx.notify();
    }

    pub(super) fn editing_row(
        &self,
        edit: &Editing,
        model: Option<impl IntoElement>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let field = &edit.field;
        let recording = &field.dictation;
        let focused = field.focused(window, cx) && !recording.read(cx).is_dictating();
        let words = field.writing_area(&self.composer_links, Size::Small, None, std::convert::identity, window, cx);
        let words = div().w_full().child(
            words.id(ElementId::Name(format!("queued-editing-{}", edit.was.client_msg_id).into())).test_support(),
        );
        let files = self
            .transcript()
            .and_then(|chat| client_transcript::Transcript::queued_files(&chat, &edit.was.prompt.files, window, cx));
        let actions = if let Some(controls) = dictation_ui::Field::controls(recording, ControlSize::Small, window, cx) {
            div().flex_none().child(controls)
        } else {
            let (cancel, save) = client_ui::queued_edit_buttons(focused);
            h_flex()
                .flex_none()
                .gap(Space::Small)
                .child(cancel.on_click(cx.listener(|t, _, window, cx| t.cancel_edit(window, cx))))
                .child(
                    save.off(self.hub == Hub::Away || edit.saving.is_some())
                        .on_click(cx.listener(|t, _, window, cx| t.save_edit(window, cx))),
                )
        };
        let footer = h_flex().w_full().gap(Space::Small).children(model).child(div().flex_1()).child(actions);
        let editor = Composer::new(words, footer)
            .attachments(files)
            .recording(recording.read(cx))
            .compact(focused, cx)
            .on_action(cx.listener(|t, _: &Escape, window, cx| t.cancel_edit(window, cx)));
        div().p(Space::XSmall).child(editor).into_any_element()
    }

    fn queued_dictation(&mut self, event: &dictation_ui::Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            dictation_ui::Event::Ended { submit: true } => self.save_edit(window, cx),
            dictation_ui::Event::Error(message) => cx.emit(PaneEvent::Error(message.clone())),
            dictation_ui::Event::Started => {
                let within = self.composer_within(false);
                if let Some(editing) = &mut self.queue_edit {
                    editing.dictated_in = Some(within);
                }
            }
            dictation_ui::Event::Ended { submit: false } => {}
        }
    }

    /// A change that leaves the prompt saying nothing and carrying nothing keeps what was there. While the hub is away,
    /// the editor stays open with what's typed, for when it's back.
    pub(super) fn save_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hub == Hub::Away {
            return;
        }
        let Some(editing) = &self.queue_edit else { return };
        if editing.saving.is_some()
            || editing.field.dictation.update(cx, |field, cx| field.finish_before_submit(true, cx))
        {
            return;
        }
        let text = editing.field.text(cx);
        if self.cannot_queue_goal(&text, cx) {
            return;
        }
        if !says_or_carries(&text, editing.was.prompt.files.len()) || text == editing.was.prompt.text {
            self.cancel_edit(window, cx);
            return;
        }

        let Some(edit) = &mut self.queue_edit else { return };
        if let Some(within) = edit.dictated_in.take() {
            edit.field.dictation.update(cx, |field, cx| field.sent(within, text.clone(), cx));
        }
        let input = edit.field.input.entity_id();
        let (chat, id, revision) = (edit.chat_id.clone(), edit.was.client_msg_id.clone(), edit.was.revision);
        let changing = self.linked.send(|api: PromptsClient| api.edit_queued(chat, id, revision, text.clone()));
        edit.saving = Some(text);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = worded("change that", changing.await);
            let _ = this.update_in(cx, |pane, window, cx| {
                let result = result.map_err(|why| cx.emit(PaneEvent::Error(why)));
                let Some(edit) = pane.queue_edit.as_mut().filter(|e| e.field.input.entity_id() == input) else {
                    return;
                };
                cx.notify();
                let (Ok(revision), Some(text)) = (result, edit.saving.take()) else { return };
                if *edit.field.input.read(cx).text() != text || edit.field.dictation.read(cx).is_dictating() {
                    edit.was.prompt.text = text;
                    edit.was.revision = revision;
                    return;
                }
                let focused = edit.field.focused(window, cx);
                pane.queue_edit = None;
                if focused {
                    pane.focus_composer(window, cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn cancel_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editing) = &self.queue_edit
            && editing.field.dictation.read(cx).is_dictating()
        {
            cx.propagate();
            return;
        }
        self.queue_edit = None;
        self.focus_composer(window, cx);
        cx.notify();
    }

    /// Closes the editor of a prompt that was sent or taken out.
    pub(in super::super) fn keep_edit_valid(&mut self, cx: &mut Context<Self>) {
        let Some(editing) = &self.queue_edit else { return };
        let Some(queue) = self.queue().filter(|queue| queue.chat == editing.chat_id) else { return };
        if queue.rows.iter().any(|queued| queued.client_msg_id == editing.was.client_msg_id) {
            return;
        }
        let submitted = editing.saving.as_ref().unwrap_or(&editing.was.prompt.text);
        let changed = *editing.field.input.read(cx).text() != *submitted;
        self.queue_edit = None;
        if changed {
            cx.emit(PaneEvent::Error("That left the queue before the change was saved.".to_string()));
        }
    }
}
