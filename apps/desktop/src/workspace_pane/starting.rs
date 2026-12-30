use gpui_kit::{Context, Entity, IntoElement, Subscription, Window};
use protocol::model::ChatId;

use super::{PaneEvent, WorkspacePane, composer};
use crate::new_workspace::{FollowUp, NewWorkspacePane};

pub(super) struct Handoff {
    pub(super) page: Entity<NewWorkspacePane>,
    saved: Option<ChatId>,
    subscriptions: Vec<Subscription>,
}

pub(crate) enum FirstIssue {
    Transfer,
    Unsent { message: String, next: Option<Box<super::Composed>> },
}

impl WorkspacePane {
    pub fn starting_chat(&self) -> bool {
        self.start.is_some()
    }

    pub(super) fn first_issue(&self, window: &Window, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (chat, issue) = self.start_error.as_ref()?;
        if Some(chat) != self.active.as_ref() {
            return None;
        }
        let (message, label) = match issue {
            FirstIssue::Transfer => ("Couldn’t copy all files. Nothing was sent.", "View draft"),
            FirstIssue::Unsent { message, .. } => (message.as_str(), "Try again"),
        };
        let retry =
            look::button("first-prompt-recovery", look::ButtonKind::Borderless, look::ControlSize::Regular, label)
                .on_click(cx.listener(|t, _, window, cx| match t.start_error.as_ref() {
                    Some((_, FirstIssue::Transfer)) => {
                        t.start_error = None;
                        cx.emit(PaneEvent::ViewDraft(t.workspace().project_id.clone()));
                    }
                    Some((_, FirstIssue::Unsent { .. })) => t.submit(composer::Submission::Send, window, cx),
                    None => {}
                }));
        let notice = client_ui::workspace_start::feedback(message.to_owned(), retry, window, cx);
        Some(client_transcript::around_column(notice))
    }

    pub(crate) fn starting(
        &mut self,
        page: Entity<NewWorkspacePane>,
        saved: Option<ChatId>,
        problem: Option<FirstIssue>,
        visible: bool,
        cx: &mut Context<Self>,
    ) {
        let subscriptions = vec![cx.observe(&page, |pane, _, cx| {
            pane.finish_if_hidden(cx);
            cx.notify();
        })];
        self.start = Some(Handoff { page, saved, subscriptions });
        self.sync_chat_reads(cx);
        self.transcripts_shown(cx);
        self.follow_start(cx);
        self.start_error = self.active.clone().zip(problem);
        // The first draft may have been returned to this chat. Let activation restore it first.
        if !visible {
            self.finish_if_hidden(cx);
        }
        cx.notify();
    }

    pub(super) fn follow_start(&mut self, cx: &mut Context<Self>) {
        if let (Some(chat), Some(start)) = (self.transcript(), &mut self.start) {
            if let Some(first) = &start.saved {
                chat.update(cx, |view, _| view.first_prompt_saved(first));
            }
            start.subscriptions.push(cx.observe(&chat, |_, _, cx| cx.notify()));
        }
    }

    pub(super) fn finish_if_hidden(&self, cx: &mut Context<Self>) {
        if self.reads.draft_ready
            && !self.drawn()
            && self.start.as_ref().is_some_and(|start| !start.page.read(cx).taking_input(cx))
        {
            self.with_window(cx, Self::finish_start);
        }
    }

    /// Decide before the window fits either sidebar, so the chat starts at the width the preview ended at.
    pub(crate) fn open_when_ready(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(start) = &self.start else { return };
        let page = start.page.read(cx);
        let waiting = self.transcript().is_none_or(|transcript| {
            let chat = transcript.read(cx);
            !chat.current_window()
                && !chat.log().missing()
                && chat.log().retry().is_none()
                && self.hub == composer::Hub::Here
        });
        if !self.reads.draft_ready || page.taking_input(cx) || page.lifting(window, cx) || waiting {
            return;
        }
        self.finish_start(window, cx);
        // Reveal the workspace details in the space already set aside for them.
        self.arrival = look::motion::Sliding::at(0.0);
        self.arrival.go(1.0, cx);
    }

    fn finish_start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.reads.draft_ready {
            return;
        }
        let Some(Handoff { page, .. }) = self.start.take() else { return };
        let FollowUp { input, files } = page.update(cx, NewWorkspacePane::follow_up);
        let returned = self.composer.text(cx);
        let text = input.read(cx).text().to_string();
        let changed = !text.is_empty() || files.has_items();
        self.composer = composer::new_input(Some(input), window, cx);
        if let Some((_, FirstIssue::Unsent { next, .. })) = &mut self.start_error {
            if changed {
                *next = Some(Box::new(super::Composed { text, files }));
            }
            self.composer.restore_at_end(returned, window, cx);
        } else if changed {
            if !returned.is_empty() {
                self.composer.restore_at_end(crate::attached::joined(returned, &text), window, cx);
            }
            for problem in self.attached.append(files) {
                cx.emit(PaneEvent::Error(problem));
            }
            self.keep_typed(true, cx);
        } else if !returned.is_empty() {
            self.composer.restore_at_end(returned, window, cx);
        }
        self.showing_changed(cx);
        cx.notify();
    }
}
