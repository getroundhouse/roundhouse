use std::sync::Arc;

use client_core::{DraftChange, Drafts, FileToSend, FilesFor, KeptDraft, NotAttached, ReadBack};
use client_ui::attached::{self, Attachments};
use gpui_kit::component::input::TextareaState;
use gpui_kit::{ClipboardEntry, ClipboardItem, Context};
use protocol::attachment::{Attachment, MAX_PER_PROMPT};
use protocol::model::{AttachmentId, ChatId, DraftToKeep};

use super::view::ChatView;

pub(super) struct Kept {
    drafts: Drafts,
    /// What the hub has or has been handed, so restoring it isn't counted as typing.
    draft: DraftToKeep,
    pub(super) files: Attachments,
    /// A chat reopened while its draft is uploading can know the IDs before its record has the files.
    missing: Vec<AttachmentId>,
    reading: Vec<Attachment>,
}

impl Kept {
    pub(super) fn new(drafts: Drafts) -> Self {
        Self { drafts, draft: DraftToKeep::default(), files: Attachments::default(), missing: vec![], reading: vec![] }
    }

    pub(super) fn restoring(&self) -> bool {
        !self.missing.is_empty()
    }

    fn ids(&self) -> Vec<AttachmentId> {
        let mut ids: Vec<_> = self.files.ids().collect();
        if self.restoring() {
            ids.extend(self.missing.iter().cloned());
            let order = &self.draft.files;
            ids.sort_by_key(|id| order.iter().position(|old| old == id).unwrap_or(order.len()));
        }
        ids
    }
}

impl ChatView {
    /// A reconnect leaves the message editable. A failed read or a switch to another chat doesn't.
    pub(super) fn draft_ready(&self) -> bool {
        self.shown.as_ref().zip(self.reads.selected.as_ref()).is_some_and(|(shown, reads)| {
            shown.draft.is_some() && *reads.id() == shown.chat.id && reads.composer(&shown.chat).is_ok()
        })
    }

    pub(super) fn paste(&mut self, item: &ClipboardItem, cx: &mut Context<Self>) -> bool {
        let files = item.entries().iter().filter_map(|entry| match entry {
            ClipboardEntry::Image(image) => Some(attached::pasted_image(image.clone())),
            ClipboardEntry::String(_) | ClipboardEntry::ExternalPaths(_) => None,
        });
        self.attach(files, cx)
    }

    pub(super) fn space_for_files(&self) -> usize {
        MAX_PER_PROMPT.saturating_sub(self.kept.missing.len() + self.kept.files.len())
    }

    pub(super) fn attach(
        &mut self,
        files: impl Iterator<Item = Result<FileToSend, NotAttached>>,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.draft_ready() {
            return false;
        }
        let mut files = files.peekable();
        if files.peek().is_none() {
            return false;
        }
        if self.kept.files.add_files(files, self.kept.missing.len()) {
            self.keep_typed(true, cx);
        }
        self.composer.input.update(cx, TextareaState::close_edit_menu);
        cx.notify();
        true
    }

    pub(super) fn remove_attached(&mut self, id: &AttachmentId, cx: &mut Context<Self>) {
        if let Some(file) = self.kept.files.remove(id) {
            self.keep_typed(true, cx);
            if let Some(kept_for) = file.kept_for {
                self.kept.drafts.detach(kept_for, id);
            }
        }
        cx.notify();
    }

    /// `at_once` keeps it now, for a change nobody's still typing, such as the composer emptied by sending.
    pub(super) fn keep_typed(&mut self, at_once: bool, cx: &mut Context<Self>) {
        let Some(shown) = self.shown.as_ref().filter(|shown| shown.draft.is_some()) else { return };
        let text = self.put_back.clone().unwrap_or_else(|| self.composer.text(cx));
        let files = self.kept.ids();
        if text == self.kept.draft.text && files == self.kept.draft.files {
            return;
        }
        let draft = DraftToKeep { text, files, ..DraftToKeep::default() };
        let id = shown.chat.id.clone();
        self.kept.files.keep(&self.kept.drafts, &FilesFor::Chat(id.clone()));
        self.kept.draft.clone_from(&draft);
        let change = DraftChange::Composer(id, draft);
        if at_once {
            self.kept.drafts.set(change);
        } else {
            self.kept.drafts.typed(change);
        }
    }

    pub(super) fn received_draft(
        &mut self,
        draft: &Arc<protocol::client::chat_drafts::KeptDraft>,
        cx: &mut Context<Self>,
    ) {
        let Some(shown) = &mut self.shown else { return };
        if shown.draft.replace(draft.clone()).is_some() {
            self.take_draft_from_elsewhere(false, cx);
            return;
        }
        // A refused send can return a prompt before the first saved draft arrives.
        let returned = self.put_back.take().unwrap_or_else(|| self.composer.text(cx));
        let files = std::mem::take(&mut self.kept.files);
        self.take_draft(draft, cx);
        if !returned.is_empty() {
            let saved = self.put_back.take().unwrap_or_default();
            self.put_back = Some(if saved.is_empty() { returned } else { attached::joined(saved, &returned) });
        }
        for problem in self.kept.files.append(files) {
            self.say(&problem, cx);
        }
        self.keep_typed(true, cx);
        self.dictation_follows_the_composer(cx);
        cx.notify();
    }

    fn take_draft(&mut self, draft: &protocol::client::chat_drafts::KeptDraft, cx: &mut Context<Self>) {
        let kept = &mut self.kept;
        kept.draft = kept.drafts.take_composer(draft);
        self.put_back = Some(kept.draft.text.clone());
        let ids = &kept.draft.files;
        kept.files.retain(|id| ids.contains(id));
        kept.files.order_as(ids);
        let here: Vec<_> = kept.files.ids().collect();
        kept.missing = ids.iter().filter(|id| !here.contains(id)).cloned().collect();
        kept.reading.clear();
        self.read_files(cx);
    }

    pub(super) fn take_draft_from_elsewhere(&mut self, reconnected: bool, cx: &mut Context<Self>) {
        let Some(shown) = &self.shown else { return };
        let Some(editor) = &self.reads.selected else { return };
        let Ok(Some(draft)) = editor.composer(&shown.chat) else { return };
        if !shown.draft.as_ref().is_some_and(|saved| Arc::ptr_eq(saved, &draft)) {
            return;
        }
        if self.kept.drafts.from_elsewhere(&KeptDraft::composer(&draft)) {
            self.take_draft(&draft, cx);
            cx.notify();
        } else if self.kept.restoring() {
            if reconnected {
                self.kept.reading.clear();
            }
            self.read_files(cx);
        }
    }

    fn read_files(&mut self, cx: &mut Context<Self>) {
        let Some(shown) = &self.shown else { return };
        if !self.kept.restoring() || !self.kept.reading.is_empty() {
            return;
        }
        let Some(saved) = &shown.draft else { return };
        let find = |id: &AttachmentId| saved.draft.files.iter().find(|file| file.id == *id).cloned();
        let Some(files) = self.kept.missing.iter().map(find).collect::<Option<Vec<_>>>() else { return };
        let chat = shown.chat.id.clone();
        self.kept.reading.clone_from(&files);
        attached::read_back(
            self.hub.clone(),
            FilesFor::Chat(chat.clone()),
            files,
            move |view: &mut Self, read, cx| view.brought_back(&chat, read, cx),
            cx,
        );
    }

    fn brought_back(&mut self, chat: &ChatId, read: ReadBack, cx: &mut Context<Self>) {
        if self.chat() != Some(chat) {
            return;
        }
        let Some(back) = read.came_back(&self.kept.reading) else { return };
        self.kept.reading.clear();
        self.kept.missing.clear();
        let mut problems = self.kept.files.bring_back(back.files, &FilesFor::Chat(chat.clone()));
        self.kept.files.order_as(&self.kept.draft.files);
        problems.extend(back.unread.iter().map(ToString::to_string));
        if !problems.is_empty() {
            self.say(&problems.join("\n"), cx);
        }
        cx.notify();
    }
}
