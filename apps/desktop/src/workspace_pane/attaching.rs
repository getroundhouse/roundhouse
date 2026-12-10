//! `crate::attached` reads, checks and draws the files, and the hub keeps each chat's with its draft, as `keeping.rs`
//! says.

use std::path::PathBuf;

use client_core::{FileToSend, FilesFor};
use gpui_kit::{AnyElement, ClipboardItem, Context, IntoElement as _, Styled as _, Window};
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
    /// Leaves text to the composer. Returns whether it took it.
    pub fn paste(&self, item: &ClipboardItem, cx: &mut Context<Self>) -> bool {
        let Some(reading) = attached::pasted(item) else { return false };
        // The chat showing when the files came, even if another is showing by the time they're read.
        let (chat, into) = (self.active.clone(), self.active.clone());
        attached::read_into(
            reading,
            cx,
            move |t| t.files_for(into.as_ref()),
            move |t, problems, cx| {
                t.attached_to(chat.as_ref(), problems, cx);
            },
        );
        true
    }

    pub(crate) fn attach_paths(&self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let (chat, into) = (self.active.clone(), self.active.clone());
        attached::read_paths_into(
            paths,
            cx,
            move |t| t.files_for(into.as_ref()),
            move |t, problems, cx| {
                t.attached_to(chat.as_ref(), problems, cx);
            },
        );
    }

    /// Keeps the draft the files were read into: `chat`'s, unless it closed meanwhile, or with no `chat`, the showing
    /// chat's. Tells of any problems.
    fn attached_to(&mut self, chat: Option<&SessionId>, problems: Vec<String>, cx: &mut Context<Self>) {
        match chat {
            // Closed while they were read, so they go with it.
            Some(chat) if !self.open_sessions().any(|session| &session.id == chat) => {
                if let Some(held) = self.chats.get_mut(chat) {
                    held.draft = None;
                }
            }
            Some(chat) => self.keep_draft(chat, cx),
            None => self.keep_typed(true, cx),
        }
        for problem in problems {
            cx.emit(PaneEvent::Error(problem));
        }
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
    fn remove_attached(&mut self, id: &AttachmentId, cx: &mut Context<Self>) {
        let kept_in = self.attached.remove(id);
        self.keep_typed(true, cx);
        if let Some(given @ FilesFor::Chat(_)) = kept_in {
            self.keeper.detach(given, id);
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
        if !text.is_empty() && self.active.as_ref() == Some(&chat) {
            // Setting the composer needs the window.
            self.with_window(cx, move |t, window, cx| {
                let text = joined(text, &t.composer.read(cx).text().to_string());
                t.composer.update(cx, |c, cx| c.set_value(text, window, cx));
                t.keep_typed(true, cx);
            });
        } else {
            if !text.is_empty() {
                let draft = self.held(&chat).draft.get_or_insert_default();
                draft.text = joined(text, &draft.text);
            }
            self.keep_draft(&chat, cx);
        }
        cx.notify();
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

    pub(crate) fn attached_tiles(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tiles = self.attached.tiles("composer-attachments", window, cx, Self::remove_attached)?;
        Some(tiles.px(look::Space::Medium).pt(look::Space::Medium).into_any_element())
    }
}
