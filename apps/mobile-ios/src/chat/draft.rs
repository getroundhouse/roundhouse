//! Files the desktop attached stay in the draft, since the phone can't show them, and leaving them out would lose them.

use client_core::{DraftChange, Drafts, KeptDraft};
use gpui_kit::Context;
use protocol::model::DraftToKeep;

use super::view::ChatView;

pub(super) struct Kept {
    drafts: Drafts,
    /// What the hub has of the composer, or has been handed, so a draft put in the composer from the hub isn't handed
    /// back to it as typed.
    draft: DraftToKeep,
}

impl Kept {
    pub(super) fn new(drafts: Drafts) -> Self {
        Self { drafts, draft: DraftToKeep::default() }
    }
}

impl ChatView {
    /// `at_once` keeps it now, for a change nobody's still typing, such as the composer emptied by sending.
    pub(super) fn keep_typed(&mut self, at_once: bool, cx: &mut Context<Self>) {
        let Some(shown) = &self.shown else { return };
        let text = self.composer.read(cx).value().to_string();
        let goal_budget_tokens = shown.goal.budget_to_keep(&text);
        if text == self.kept.draft.text && self.kept.draft.goal_budget_tokens == goal_budget_tokens {
            return;
        }
        let draft = DraftToKeep { text, files: self.kept.draft.files.clone(), goal_budget_tokens };
        self.kept.draft.clone_from(&draft);
        let change = DraftChange::Composer(shown.session.id.clone(), draft);
        if at_once {
            self.kept.drafts.set(change);
        } else {
            self.kept.drafts.typed(change);
        }
    }

    pub(super) fn take_draft(&mut self) {
        let Some(shown) = &mut self.shown else { return };
        self.kept.draft = self.kept.drafts.take_composer(&shown.session);
        shown.goal.restore_budget(self.kept.draft.goal_budget_tokens);
        self.put_back = Some(self.kept.draft.text.clone());
    }

    pub(super) fn take_draft_from_elsewhere(&mut self, cx: &mut Context<Self>) {
        let Some(shown) = &self.shown else { return };
        if self.kept.drafts.from_elsewhere(&KeptDraft::composer(&shown.session)) {
            self.take_draft();
            cx.notify();
        }
    }
}
