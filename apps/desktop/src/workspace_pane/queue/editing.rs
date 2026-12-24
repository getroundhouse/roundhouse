use client_core::{ClientError, NotTaken, Written};
use client_ui::{Composer, MessageEditor, MessageOptions};
use gpui_kit::component::input::{Escape, InputEvent};
use gpui_kit::component::{Size, h_flex};
use gpui_kit::{
    AnyElement, Context, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, Styled,
    TestSupportExt as _, Window, div,
};
use look::{ControlSize, Space};
use protocol::client::ErrorCode;
use protocol::client::queue::{SessionChangeQueued, SessionSendQueued, SessionUnqueue};
use protocol::model::{ClientMessageId, QueuedPrompt, SessionId};
use protocol::prompt::{Prompt, says_or_carries};

use super::super::composer::Hub;
use super::super::dictating::Then;
use super::super::{PaneEvent, WorkspacePane};

pub(in super::super) struct Editing {
    pub(in super::super) session_id: SessionId,
    /// The queued prompt as it was before editing, so a change can be told from none, and what it carries still shows.
    pub(in super::super) was: QueuedPrompt,
    pub(in super::super) field: MessageEditor,
    /// A different edit in this chat can have a recording left over when it was discarded.
    dictated_in: Option<dictation_ui::Within>,
}

impl WorkspacePane {
    /// It shows at once, faint, until the hub has it, and if the hub can't take it, it goes back to its chat's
    /// composer, so nothing is lost. While something's being dictated, that's once the last of it has gone in.
    pub fn queue_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hub == Hub::Away || self.selecting_model() || self.once_dictated(Then::Queue, cx) {
            return;
        }
        let text = self.composer.text(cx);
        if self.cannot_queue_goal(&text, cx) {
            return;
        }
        if !says_or_carries(&text, self.attached.len()) {
            return;
        }
        let Some(session) = self.session() else { return };
        let session_id = session.id.clone();
        let mut prompt = Prompt::new(text).with_composer(session);
        prompt.files = self.attached.take();
        self.emptied_by_sending(window, cx);
        let queueing = self.linked.start_queueing(&session_id, Written::new(prompt));
        cx.spawn(async move |this, cx| {
            let queued = queueing.recv().await;
            let _ = this.update(cx, |t, cx| {
                if let Err(NotTaken { error, prompt }) = queued {
                    t.give_back(Some(&session_id), prompt, cx);
                    cx.emit(PaneEvent::Error(client_core::refusals::couldnt("queue that", &error)));
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Sends a queued message now, into the turn the agent is working on, which steers it, or as a new turn.
    pub fn send_queued_now(&mut self, client_msg_id: ClientMessageId, cx: &mut Context<Self>) {
        let Some(session_id) = self.active.clone() else { return };
        let sending = self.linked.ask(SessionSendQueued { id: session_id, client_msg_id });
        cx.spawn(async move |this, cx| {
            if let Err(e) = sending.recv().await {
                let _ =
                    this.update(cx, |_, cx| cx.emit(PaneEvent::Error(client_core::refusals::couldnt("send that", &e))));
            }
        })
        .detach();
    }

    fn cannot_queue_goal(&self, text: &str, cx: &mut Context<Self>) -> bool {
        let goal = client_core::goals::objective(text).is_some()
            && self.session().is_some_and(|s| self.shown.all().offers_goals(s));
        if goal {
            cx.emit(PaneEvent::Error("Send the goal directly. Only prompts can be queued.".into()));
        }
        goal
    }

    pub fn unqueue(&mut self, client_msg_id: ClientMessageId, cx: &mut Context<Self>) {
        let Some(session_id) = self.active.clone() else { return };
        let removing = self.linked.ask(SessionUnqueue { id: session_id, client_msg_id });
        cx.spawn(async move |this, cx| {
            if let Err(e) = removing.recv().await {
                let said = client_core::refusals::couldnt("take that out of the queue", &e);
                let _ = this.update(cx, |_, cx| cx.emit(PaneEvent::Error(said)));
            }
        })
        .detach();
    }

    /// Enter saves it and Escape leaves it as it was.
    pub fn edit_queued(&mut self, queued: &QueuedPrompt, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session_id) = self.active.clone() else { return };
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
        self.queue_edit = Some(Editing { session_id, was: queued.clone(), field, dictated_in: None });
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
        let words =
            field.writing_area(&self.composer_references.links, Size::Small, None, std::convert::identity, window, cx);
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
                    save.off(self.hub == Hub::Away).on_click(cx.listener(|t, _, window, cx| t.save_edit(window, cx))),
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
        if editing.field.dictation.update(cx, |field, cx| field.finish_before_submit(true, cx)) {
            return;
        }
        let text = editing.field.text(cx);
        if self.cannot_queue_goal(&text, cx) {
            return;
        }
        let Some(Editing { session_id, was, field, dictated_in }) = self.queue_edit.take() else { return };
        if says_or_carries(&text, was.prompt.files.len()) && text != was.prompt.text {
            if let Some(within) = dictated_in {
                field.dictation.update(cx, |field, cx| field.sent(within, text.clone(), cx));
            }
            self.change_queued(session_id, was.client_msg_id, text, cx);
        }
        self.focus_composer(window, cx);
        cx.notify();
    }

    /// Changes a queued prompt's text, unless the agent has it or it's been taken out by then.
    pub(super) fn change_queued(
        &mut self,
        session_id: SessionId,
        client_msg_id: ClientMessageId,
        text: String,
        cx: &mut Context<Self>,
    ) {
        let changing = self.linked.ask(SessionChangeQueued { id: session_id, client_msg_id, text });
        cx.spawn(async move |this, cx| {
            if let Err(e) = changing.recv().await {
                let _ = this.update(cx, |_, cx| cx.emit(PaneEvent::Error(not_changed(&e))));
            }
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

    /// The hub takes a prompt out of the queue when it sends it.
    pub(in super::super) fn keep_edit_valid(&mut self, cx: &mut Context<Self>) {
        let Some(editing) = &self.queue_edit else { return };
        let session = self.shown.session(&editing.session_id);
        let id = &editing.was.client_msg_id;
        let still_queued = session.is_some_and(|s| s.queued.iter().any(|queued| queued.client_msg_id == *id));
        if still_queued {
            return;
        }
        let changed = *editing.field.input.read(cx).text() != editing.was.prompt.text;
        self.queue_edit = None;
        if changed {
            cx.emit(PaneEvent::Error("The agent got that before the change was saved.".to_string()));
        }
    }
}

fn not_changed(error: &ClientError) -> String {
    match error {
        ClientError::Api(e) if e.code == ErrorCode::Conflict => {
            "The agent got that before the change was saved.".into()
        }
        ClientError::Api(e) if e.code == ErrorCode::NotFound => {
            "That was taken out of the queue before the change was saved.".into()
        }
        _ => client_core::refusals::couldnt("change that", error),
    }
}
