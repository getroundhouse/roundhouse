//! `crate::attached` reads, checks and draws the files, and the hub keeps each chat's with its draft, as `keeping.rs`
//! says.

use client_core::{FileToSend, FilesFor};
use gpui_kit::{App, Context};
use protocol::model::{AttachmentId, SessionId};
use protocol::prompt::{Prompt, says_or_carries};

use super::{PaneEvent, WorkspacePane};
use crate::attached::{self, Attachments, joined};

#[derive(Default)]
pub(crate) struct Composed {
    pub(crate) text: String,
    pub(crate) files: Attachments,
}

impl Composed {
    pub(crate) fn has_anything(&self) -> bool {
        says_or_carries(&self.text, self.files.len())
    }
}

/// A prompt given back while no chat shows, kept for the first chat that shows.
#[derive(Default)]
pub(crate) struct Waiting {
    pub(crate) draft: Composed,
    /// Whether that chat is asked into plan mode.
    pub(crate) to_plan: bool,
}

impl WorkspacePane {
    pub(super) fn attach(&self, reading: attached::Reading, cx: &mut Context<Self>) {
        // The chat showing when the files came, even if another is showing by the time they're read.
        let chat = self.active.clone();
        attached::read_into(reading, cx, move |t, read, cx| {
            // Don't recreate a draft for a chat that closed while reading.
            if let Some(id) = &chat
                && !t.open_sessions().any(|session| &session.id == id)
            {
                return;
            }
            let id = chat.as_ref().or(t.active.as_ref());
            let reserved = id.and_then(|id| t.chats.get(id)?.restoring.as_ref()).map_or(0, Vec::len);
            if t.files_for(chat.as_ref()).add_files(read, reserved) {
                match &chat {
                    Some(id) => t.keep_draft(id, cx),
                    None => t.keep_typed(true, cx),
                }
            }
        });
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn attached_names(&self) -> Vec<String> {
        self.attached.names()
    }

    /// Removes an attachment as its button does, for a test, since the button only shows under the pointer.
    #[cfg(any(test, feature = "testing"))]
    pub fn click_remove(&mut self, id: &AttachmentId, cx: &mut Context<Self>) {
        self.remove_attached(id, cx);
    }

    /// The hub lets go of it once the draft without it is kept, since it keeps a file a draft names.
    pub(super) fn remove_attached(&mut self, id: &AttachmentId, cx: &mut Context<Self>) {
        if let Some(file) = self.attached.remove(id) {
            self.keep_typed(true, cx);
            if let Some(given @ FilesFor::Chat(_)) = file.kept_for {
                self.keeper.detach(given, id);
            }
        }
        cx.notify();
    }

    /// It goes before anything typed or attached since. With no chat, it goes to the one showing, or if none is yet, to
    /// the first that shows.
    pub(crate) fn give_back(&mut self, chat: Option<&SessionId>, prompt: Prompt<FileToSend>, cx: &mut Context<Self>) {
        let Prompt { text, files, .. } = prompt;
        let Some(chat) = chat.or(self.active.as_ref()).cloned() else {
            let waiting = &mut self.waiting.get_or_insert_default().draft;
            let problems = waiting.files.put_back(files);
            if !text.is_empty() {
                waiting.text = joined(text, &waiting.text);
            }
            for problem in problems {
                cx.emit(PaneEvent::Error(problem));
            }
            return;
        };
        for problem in self.files_for(Some(&chat)).put_back(files) {
            cx.emit(PaneEvent::Error(problem));
        }
        if text.is_empty() {
            self.keep_draft(&chat, cx);
        } else if self.active.as_ref() == Some(&chat) {
            // Setting the composer needs the window.
            self.with_window(cx, move |t, window, cx| {
                if t.active.as_ref() == Some(&chat) {
                    let text = joined(text, &t.composer.text(cx));
                    t.composer.restore(text, 0, window, cx);
                    t.keep_typed(true, cx);
                } else {
                    t.return_to_draft(&chat, text, cx);
                }
            });
        } else {
            self.return_to_draft(&chat, text, cx);
        }
        cx.notify();
    }

    fn return_to_draft(&mut self, chat: &SessionId, text: String, cx: &App) {
        let draft = self.held(chat).draft.get_or_insert_default();
        draft.text = joined(text, &draft.text);
        self.keep_draft(chat, cx);
    }

    /// Asks for plan mode in the chat that a prompt written in plan mode was given back to, so it isn't then sent with
    /// full access. With no chat, it's asked for in the one [`Self::give_back`] gave the prompt to.
    pub(crate) fn plan_given_back(&mut self, chat: Option<&SessionId>, cx: &mut Context<Self>) {
        match chat.or(self.active.as_ref()).cloned() {
            Some(chat) => self.want_plan_mode(chat, true, cx),
            None => self.waiting.get_or_insert_default().to_plan = true,
        }
    }

    /// The composer's files while it's showing, or else its draft's.
    pub(super) fn files_for(&mut self, chat: Option<&SessionId>) -> &mut Attachments {
        match chat {
            Some(chat) if self.active.as_ref() != Some(chat) => {
                &mut self.held(chat).draft.get_or_insert_default().files
            }
            _ => &mut self.attached,
        }
    }
}
