//! Hidden or repurposed comments can't keep the microphone, even though the diff keeps their input.

use client_core::hints::Field;
use gpui_kit::{App, Context, Window};

use super::{FileDiff, FileDiffEvent, LineAt};

impl FileDiff {
    pub(super) fn about(&self, typed: &str, cx: &App) -> dictation_ui::About {
        let Some(draft) = &self.draft else { return dictation_ui::About::default() };
        let review = self.review.read(cx);
        let listing = review.listing();
        let changed =
            listing.into_iter().flat_map(|listing| listing.rows.iter()).map(|file| file.path.as_ref()).collect();
        let picked = Field::DiffComment { typed, path: &draft.position.path, changed }.picked();
        dictation_ui::About::new(self.dictated_within(cx), picked)
    }

    pub(super) fn dictated(&mut self, event: &dictation_ui::Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            dictation_ui::Event::Ended { submit: true } => self.save_draft(window, cx),
            dictation_ui::Event::Ended { submit: false } | dictation_ui::Event::Started => {}
            dictation_ui::Event::Error(message) => cx.emit(FileDiffEvent::Error(message.clone())),
        }
    }

    pub(super) fn dictated_within(&self, cx: &App) -> dictation_ui::Within {
        let workspace = Some(self.review.read(cx).workspace_id().to_string());
        dictation_ui::Within { workspace, ..dictation_ui::Within::default() }
    }

    pub fn set_in_sight(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.in_sight = shown;
        if !shown {
            self.drag = None;
        }
        if self.links.set_shown(shown) {
            cx.notify();
        }
        if let Some(draft) = &self.draft {
            let shown = self.dictation_is_shown(&draft.position, cx);
            draft.editor.dictation.update(cx, |field, cx| field.set_enabled(shown, cx));
        }
    }

    pub(super) fn dictation_is_shown(&self, position: &LineAt, cx: &App) -> bool {
        self.in_sight
            && self.path.as_ref() == Some(&position.path)
            && self.file(cx).is_some_and(|file| !file.is_binary())
    }
}
