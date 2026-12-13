use client_core::{ClientError, NotTaken, Written};
use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::{AppContext as _, Context, Entity, Subscription, Window};
use protocol::client::ErrorCode;
use protocol::client::queue::{SessionChangeQueued, SessionSendQueued, SessionUnqueue};
use protocol::model::{ClientMessageId, QueuedPrompt, SessionId};
use protocol::prompt::{Prompt, says_or_carries};

use super::super::composer::Hub;
use super::super::dictating::Then;
use super::super::{PaneEvent, WorkspacePane};

pub(in super::super) struct Editing {
    pub(super) session_id: SessionId,
    /// The queued prompt as it was before editing, so a change can be told from none, and what it carries still shows.
    pub(super) was: QueuedPrompt,
    pub(in super::super) input: Entity<TextareaState>,
    pub(super) _enter: Subscription,
}

impl WorkspacePane {
    /// It shows at once, faint, until the hub has it, and if the hub can't take it, it goes back to its chat's
    /// composer, so nothing is lost. While something's being dictated, that's once the last of it has gone in.
    pub fn queue_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.once_dictated(Then::Queue, cx) {
            return;
        }
        let text = self.composer.read(cx).text().to_string();
        let Some(session_id) = self.active.clone().filter(|_| self.hub == Hub::Here) else { return };
        if self.cannot_queue_goal(&text, cx) {
            return;
        }
        if !says_or_carries(&text, self.attached.len()) {
            return;
        }
        let files = self.attached.take();
        self.emptied_by_sending(window, cx);
        let queueing = self.linked.start_queueing(&session_id, Written::new(Prompt::carrying(text, files)));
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
        let input = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx).auto_grow(1, 8).submit_on_enter(true);
            state.set_value(queued.prompt.text.clone(), window, cx);
            state
        });
        input.update(cx, |i, cx| i.focus(window, cx));
        let enter = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { shift: false, .. } = event {
                this.save_edit(window, cx);
            }
        });
        self.queue_edit = Some(Editing { session_id, was: queued.clone(), input, _enter: enter });
        cx.notify();
    }

    /// A change that leaves the prompt saying nothing and carrying nothing keeps what was there. While the hub is away,
    /// the editor stays open with what's typed, for when it's back.
    pub(super) fn save_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hub == Hub::Away {
            return;
        }
        let Some(editing) = &self.queue_edit else { return };
        let text = editing.input.read(cx).text().to_string();
        if self.cannot_queue_goal(&text, cx) {
            return;
        }
        let Some(Editing { session_id, was, .. }) = self.queue_edit.take() else { return };
        if says_or_carries(&text, was.prompt.files.len()) && text != was.prompt.text {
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
        let changed = *editing.input.read(cx).text() != editing.was.prompt.text;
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
