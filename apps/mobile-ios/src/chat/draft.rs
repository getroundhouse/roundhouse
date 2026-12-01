//! Files the desktop attached stay in the draft, since the phone can't show them, and leaving them out would lose them.

use client_core::{DraftChange, Drafts, KeptDraft};
use gpui_kit::Context;
use protocol::model::{DraftToKeep, Session};

use super::view::ChatView;

pub(super) struct Kept {
    drafts: Drafts,
    /// What the hub has of the composer, or has been handed, so a draft put in the composer from the hub isn't handed
    /// back to it as typed.
    text: String,
}

impl Kept {
    pub(super) fn new(drafts: Drafts) -> Self {
        Self { drafts, text: String::new() }
    }
}

impl ChatView {
    /// `at_once` keeps it now, for a change nobody's still typing, such as the composer emptied by sending.
    pub(super) fn keep_typed(&mut self, at_once: bool, cx: &mut Context<Self>) {
        let Some(shown) = &self.shown else { return };
        let text = self.composer.read(cx).value().to_string();
        if text == self.kept.text {
            return;
        }
        self.kept.text.clone_from(&text);
        let files = shown.session.draft.files.iter().map(|file| file.id.clone()).collect();
        let draft = DraftToKeep { text, files };
        let change = DraftChange::Composer(shown.session.id.clone(), draft);
        if at_once {
            self.kept.drafts.set(change);
        } else {
            self.kept.drafts.typed(change);
        }
    }

    pub(super) fn take_draft(&mut self, session: &Session) {
        let text = self.kept.drafts.take_composer(session);
        self.kept.text.clone_from(&text);
        self.put_back = Some(text);
    }

    pub(super) fn take_draft_from_elsewhere(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.shown.as_ref().map(|shown| shown.session.clone()) else { return };
        if self.kept.drafts.from_elsewhere(&KeptDraft::composer(&session)) {
            self.take_draft(&session);
            cx.notify();
        }
    }
}
